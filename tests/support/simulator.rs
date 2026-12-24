//! The simulated device in a process of its own, reached over SSH, and the handle of a test on it.
//!
//! The process is this test binary running [`simulated_device`]. It answers a command by writing
//! the state of the model as a file tree and running the command's text on it with the real `sh`.

use std::env;
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use crate::device_model::{files, top_list};
use crate::program::until;
use crate::support::fake_program;
use crate::support::ssh_server::{Reply, Setup, SshServer};

const DIR: &str = "SIMULATED_DEVICE";
const FAULT: &str = "SIMULATED_FAULT";
const LOG: &str = "commands.log";
const CONFIG: &str = "device.yaml";

/// The real programs the commands need.
const PROGRAMS: [&str; 5] = ["cat", "grep", "tee", "dd", "sleep"];

/// The uptime at the start and after a restart.
const FIRST_UPTIME: u64 = 100_000;
const RESTARTED_UPTIME: u64 = 500;

/// Whether `command`, run with a tree of the model as current directory, stays in it: it names no
/// path outside and finds no program but those of its `PATH`.
///
/// A check of the text, not a sandbox: it refuses every construct the program does not use that
/// could build a path or find a program.
pub fn confined(command: &str) -> bool {
    let bare: String = command
        .chars()
        .filter(|c| !matches!(c, '\'' | '"'))
        .collect();
    // `~` is a home directory, a backslash hides a character, a dot pattern matches `..`.
    if command.contains(['\\', '`', '~'])
        || ["..", ".*", ".?", ".["].iter().any(|s| bare.contains(s))
    {
        return false;
    }
    // Builtins that leave the tree, its `PATH` or this process.
    let words = bare.split(|c: char| c.is_whitespace() || ";&|(){}<>=!".contains(c));
    if words
        .into_iter()
        .any(|word| ["cd", "command", "eval", "exec", "kill"].contains(&word))
    {
        return false;
    }
    // Only the two expansions of the program: any other may be empty and leave a `/` in front.
    let expansions_known = bare.match_indices('$').all(|(at, _)| {
        let rest = &bare[at + 1..];
        rest.starts_with('?')
            || rest.strip_prefix("pid").is_some_and(|after| {
                after.is_empty()
                    || after.starts_with([' ', ';'])
                    || (after.starts_with('/') && bare[..at].ends_with("proc/"))
            })
    });
    if !expansions_known {
        return false;
    }
    let mut left = command.to_owned();
    let mut from = 0;
    while let Some(found) = left[from..].find("/dev/null") {
        let at = from + found;
        let end = at + "/dev/null".len();
        let opens = left[..at]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || "=<>".contains(c));
        let closes = left[end..]
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || ";&|)".contains(c));
        if opens && closes {
            left.replace_range(at..end, " ");
            from = at;
        } else {
            from = end;
        }
    }
    let mut previous = None;
    left.chars().all(|c| {
        let starts_a_path = c == '/'
            && previous.is_none_or(|p: char| !(p.is_ascii_alphanumeric() || "_.-*]".contains(p)));
        previous = Some(c);
        !starts_a_path
    })
}

#[derive(Clone, Copy)]
enum Fault {
    Lost,
    Restarted,
}

struct Away {
    until: Instant,
    /// Stays away until a connection has been refused.
    needs_refusal: bool,
    refused: bool,
}

struct State {
    /// The uptime at a moment.
    uptime: (u64, Instant),
    away: Option<Away>,
}

struct Device {
    fault: Option<Fault>,
    programs: Vec<(&'static str, PathBuf)>,
    log: PathBuf,
    state: Mutex<State>,
}

impl Device {
    fn new(dir: &Path, fault: Option<Fault>) -> Self {
        let path = env::var_os("PATH").expect("a PATH");
        // Wrappers in the device's folder, not links to the real programs: a command that writes to
        // `bin/cat` then changes a temporary file, even when the tests run as root.
        let programs = PROGRAMS
            .map(|name| {
                let found = env::split_paths(&path)
                    .map(|folder| folder.join(name))
                    .find(|file| file.is_absolute() && file.is_file());
                let found = found.unwrap_or_else(|| panic!("no program {name}"));
                let body = format!("exec '{}' \"$@\"", found.display());
                (name, fake_program(dir, name, &body))
            })
            .into();
        Self {
            fault,
            programs,
            log: dir.join(LOG),
            state: Mutex::new(State {
                uptime: (FIRST_UPTIME, Instant::now()),
                away: None,
            }),
        }
    }

    fn uptime(&self) -> u64 {
        let (uptime, at) = self.state.lock().expect("state").uptime;
        let passed = Instant::now().saturating_duration_since(at);
        uptime + u64::try_from(passed.as_millis() / 10).expect("a short time")
    }

    fn restart(&self) {
        let mut state = self.state.lock().expect("state");
        let back = Instant::now() + Duration::from_secs(2);
        state.uptime = (RESTARTED_UPTIME, back);
        state.away = Some(Away {
            until: back,
            needs_refusal: false,
            refused: false,
        });
    }

    fn lose_the_network(&self) {
        self.state.lock().expect("state").away = Some(Away {
            until: Instant::now() + Duration::from_secs(1),
            needs_refusal: true,
            refused: false,
        });
    }

    /// Whether a connection is accepted now; a refused one is noted.
    fn available(&self) -> bool {
        let mut state = self.state.lock().expect("state");
        let Some(away) = &mut state.away else {
            return true;
        };
        if Instant::now() >= away.until && (!away.needs_refusal || away.refused) {
            state.away = None;
            return true;
        }
        away.refused = true;
        false
    }

    fn reply(&self, command: &str, number: usize) -> Reply {
        if command == "reboot" {
            self.restart();
            return Reply::Disconnect;
        }
        if number == 3 && command.contains("/proc/meminfo") {
            match self.fault {
                Some(Fault::Lost) => {
                    self.lose_the_network();
                    return Reply::Disconnect;
                }
                Some(Fault::Restarted) => {
                    self.restart();
                    return Reply::Disconnect;
                }
                None => {}
            }
        }
        self.run(command)
    }

    fn tree(&self, t: u64) -> TempDir {
        let tree = TempDir::new().expect("temporary directory");
        for (path, text) in files(t) {
            let file = tree.path().join(path);
            fs::create_dir_all(file.parent().expect("a folder")).expect("own directory");
            fs::write(file, text).expect("own directory");
        }
        let top = fake_program(
            tree.path(),
            "top",
            "[ \"$*\" = '-b -n 2 -d 3' ] || exit 1\ncat top.first\nsleep 3\ncat top.second",
        );
        fs::write(tree.path().join("top.first"), top_list(t, 0)).expect("own directory");
        fs::write(tree.path().join("top.second"), top_list(t + 300, t)).expect("own directory");
        fake_program(tree.path(), "sync", "exit 0");
        fake_program(tree.path(), "reboot", "exit 1");
        let bin = top.parent().expect("a folder");
        for (name, program) in &self.programs {
            symlink(program, bin.join(name)).expect("own directory");
        }
        tree
    }

    fn run(&self, command: &str) -> Reply {
        let t = self.uptime();
        let tree = self.tree(t);
        let mut text = command.to_owned();
        for path in ["/proc/", "/etc/issue", "/data/"] {
            text = text.replace(path, &path[1..]);
        }
        if !confined(&text) {
            return Reply::Output {
                stdout: String::new(),
                stderr: format!("refused: {command}\n"),
                status: 126,
            };
        }
        let output = Command::new("/bin/sh")
            .arg("-c")
            .arg(&text)
            .current_dir(tree.path())
            .env_clear()
            .env("PATH", tree.path().join("bin"))
            .stdin(Stdio::null())
            .output()
            .expect("sh runs");
        if command.contains("drop_caches") {
            thread::sleep(Duration::from_millis(250));
        }
        let status = output.status.code().map_or(255, i32::unsigned_abs);
        if status == 0 {
            let mut log = fs::read_to_string(&self.log).unwrap_or_default();
            log.push_str(&format!("{t}\t{command:?}\n"));
            fs::write(&self.log, log).expect("own directory");
        }
        Reply::Output {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            status,
        }
    }
}

/// The device process; returns at once in a test run.
#[test]
fn simulated_device() {
    let Some(dir) = env::var_os(DIR).map(PathBuf::from) else {
        return;
    };
    let fault = env::var(FAULT).ok().map(|fault| match fault.as_str() {
        "lost" => Fault::Lost,
        "restarted" => Fault::Restarted,
        other => panic!("unknown fault: {other}"),
    });
    let device = Arc::new(Device::new(&dir, fault));
    let (answering, reached) = (Arc::clone(&device), device);
    let server = SshServer::start(Setup {
        reply: Box::new(move |command, number| answering.reply(command, number)),
        available: Box::new(move || reached.available()),
        ..Setup::default()
    });
    fs::create_dir_all(dir.join(".ssh")).expect("own directory");
    let known = server.known_hosts_line(server.host_key());
    fs::write(dir.join(".ssh/known_hosts"), known).expect("own directory");
    let new = dir.join("device.yaml.new");
    fs::write(&new, server.config(&dir, "")).expect("own directory");
    // Complete once it is there.
    fs::rename(new, dir.join(CONFIG)).expect("own directory");
    // Ends with the test: its end of the pipe closes.
    io::stdin()
        .read_to_end(&mut Vec::new())
        .expect("standard input");
}

/// A running device process; it ends when dropped.
pub struct SimulatedDevice {
    process: Child,
    dir: PathBuf,
}

impl SimulatedDevice {
    /// Starts a device that records into `<dir>/result`, with `fault` "lost" or "restarted" at the
    /// third CPU sample.
    pub fn start(dir: &Path, fault: Option<&str>) -> Self {
        let mut command = Command::new(env::current_exe().expect("this test binary"));
        command
            .args(["--exact", "simulator::simulated_device", "--nocapture"])
            .env(DIR, dir)
            .env_remove(FAULT)
            .stdin(Stdio::piped())
            .stdout(Stdio::null());
        if let Some(fault) = fault {
            command.env(FAULT, fault);
        }
        let mut device = Self {
            process: command.spawn().expect("the test binary runs"),
            dir: dir.to_owned(),
        };
        until("the device is up", || {
            let ended = device.process.try_wait().expect("a child");
            assert!(ended.is_none(), "the device process ended: {ended:?}");
            device.dir.join(CONFIG).is_file()
        });
        device
    }

    /// The configuration of the program for this device.
    pub fn config(&self) -> String {
        fs::read_to_string(self.dir.join(CONFIG)).expect("device.yaml")
    }

    /// The uptimes at which the commands that contain `part` were answered.
    pub fn answered(&self, part: &str) -> Vec<u64> {
        let log = fs::read_to_string(self.dir.join(LOG)).unwrap_or_default();
        log.lines()
            .filter_map(|line| line.split_once('\t'))
            .filter(|(_, command)| command.contains(part))
            .map(|(uptime, _)| uptime.parse().expect("an uptime"))
            .collect()
    }
}

impl Drop for SimulatedDevice {
    fn drop(&mut self) {
        drop(self.process.stdin.take());
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if !matches!(self.process.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        // Fails only when the process has ended.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
