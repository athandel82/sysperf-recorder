//! Fakes of the seams `Connect` and `Clock`, an SSH server, and runners for the program.

// No test target uses every helper.
#![allow(dead_code)]

pub mod adb;
pub mod dlt;
pub mod kpi;
pub mod report;
pub mod ssh_server;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use sysperf_recorder::{
    Clock, Connect, ConnectionError, DeviceConnection, Dlt, Host, Interrupted, System, run,
};

/// A clock that only moves when it is told to.
#[derive(Clone)]
pub struct FakeClock {
    start: jiff::civil::DateTime,
    passed: Rc<Cell<Duration>>,
}

impl FakeClock {
    pub fn new() -> Self {
        Self::at(jiff::civil::date(2026, 1, 2).at(3, 4, 5, 0))
    }

    /// A clock that starts at `start`.
    pub fn at(start: jiff::civil::DateTime) -> Self {
        Self {
            start,
            passed: Rc::default(),
        }
    }

    pub fn advance(&self, time: Duration) {
        self.passed.set(self.passed.get() + time);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> jiff::civil::DateTime {
        self.start
            .checked_add(jiff::SignedDuration::try_from(self.passed.get()).expect("short time"))
            .expect("date in range")
    }

    fn elapsed(&self) -> Duration {
        self.passed.get()
    }

    fn sleep(&self, time: Duration) -> Result<(), Interrupted> {
        self.advance(time);
        Ok(())
    }
}

type Answer = Result<String, ConnectionError>;

#[derive(Default)]
struct DeviceState {
    answers: VecDeque<(Answer, Duration)>,
    /// Answers for the commands that contain the text.
    others: Vec<(&'static str, VecDeque<Answer>)>,
    clock: Option<FakeClock>,
    /// Time the commands that contain the text take.
    delays: Vec<(&'static str, Duration)>,
    commands: Vec<String>,
    /// The answers to `cat /proc/uptime` alone, the last one again and again.
    uptimes: VecDeque<Answer>,
    /// The clock the uptime follows, and its value when that clock starts.
    started: Option<(FakeClock, f64)>,
    /// The answers to `reconnect`, the last one again and again; none: `false`.
    reconnects: VecDeque<Result<bool, ConnectionError>>,
}

/// A device that answers the sample command from a list and repeats the last answer; every other
/// command gets [`device_output`].
#[derive(Clone, Default)]
pub struct FakeDevice {
    state: Rc<RefCell<DeviceState>>,
}

impl FakeDevice {
    pub fn new(answers: impl IntoIterator<Item = Answer>) -> Self {
        let device = Self::default();
        device.state.borrow_mut().answers = answers
            .into_iter()
            .map(|answer| (answer, Duration::ZERO))
            .collect();
        device
    }

    /// A device whose answers each take the given time on `clock`.
    pub fn slow(clock: &FakeClock, answers: impl IntoIterator<Item = (Answer, Duration)>) -> Self {
        let device = Self::default();
        {
            let mut state = device.state.borrow_mut();
            state.answers = answers.into_iter().collect();
            state.clock = Some(clock.clone());
        }
        device
    }

    /// Answers the commands that contain `part` from `answers` instead.
    pub fn answering(self, part: &'static str, answers: impl IntoIterator<Item = Answer>) -> Self {
        let answers = answers.into_iter().collect();
        self.state.borrow_mut().others.push((part, answers));
        self
    }

    /// Lets every command that contains `part` take `time` on `clock`.
    pub fn delaying(self, clock: &FakeClock, part: &'static str, time: Duration) -> Self {
        {
            let mut state = self.state.borrow_mut();
            state.clock = Some(clock.clone());
            state.delays.push((part, time));
        }
        self
    }

    /// Answers the question for the uptime alone from `answers`.
    pub fn with_uptimes(self, answers: impl IntoIterator<Item = Answer>) -> Self {
        self.state.borrow_mut().uptimes = answers.into_iter().collect();
        self
    }

    /// Answers the question for the uptime alone with `uptime` plus the time passed on `clock`.
    pub fn running(self, clock: &FakeClock, uptime: f64) -> Self {
        self.state.borrow_mut().started = Some((clock.clone(), uptime));
        self
    }

    /// Answers the attempts to connect again from `answers`, the last one again and again; without
    /// this there is no connection to lose.
    pub fn reconnecting(
        self,
        answers: impl IntoIterator<Item = Result<bool, ConnectionError>>,
    ) -> Self {
        self.state.borrow_mut().reconnects = answers.into_iter().collect();
        self
    }

    pub fn commands(&self) -> Vec<String> {
        self.state.borrow().commands.clone()
    }
}

impl DeviceConnection for FakeDevice {
    fn execute(&mut self, command: &str) -> Answer {
        let mut state = self.state.borrow_mut();
        state.commands.push(command.to_owned());
        if let Some(clock) = &state.clock {
            for (part, time) in &state.delays {
                if command.contains(part) {
                    clock.advance(*time);
                }
            }
        }
        // The sample commands start with the same words.
        if command == UPTIME_COMMAND {
            if let Some((clock, uptime)) = &state.started {
                let uptime = uptime + clock.elapsed().as_secs_f64();
                return Ok(format!("{uptime:.2} 1.00\n"));
            }
            return next_of(&mut state.uptimes).expect("the fake device has an uptime");
        }
        let others = &mut state.others;
        if let Some((_, answers)) = others.iter_mut().find(|(part, _)| command.contains(*part)) {
            return next_of(answers).expect("the fake device has an answer");
        }
        if !command.contains("/proc/meminfo") {
            return Ok(device_output(command));
        }
        let (answer, time) = next_of(&mut state.answers).expect("the fake device has an answer");
        if let Some(clock) = &state.clock {
            clock.advance(time);
        }
        answer
    }

    fn reconnect(&mut self) -> Result<bool, ConnectionError> {
        next_of(&mut self.state.borrow_mut().reconnects).unwrap_or(Ok(false))
    }
}

/// The command that asks only for the uptime.
pub const UPTIME_COMMAND: &str = "cat /proc/uptime";

/// The next answer of a list; the last one stays.
fn next_of<T: Clone>(answers: &mut VecDeque<T>) -> Option<T> {
    if answers.len() > 1 {
        answers.pop_front()
    } else {
        answers.front().cloned()
    }
}

/// The part of the sample command's output that holds the memory.
const MEMINFO: &str =
    "MemTotal:        2048000 kB\nMemFree:         1024000 kB\nMemAvailable:    1536000 kB\n";

/// The output of the sample command for one core.
pub fn sample() -> Answer {
    Ok(format!(
        "1000.00 500.00\ncpu 1 2 3 4 5 6 7 8 9 10\ncpu0 1 2 3 4 5 6 7 8 9 10\n{MEMINFO}"
    ))
}

/// The processes a healthy device lists, each with a different state.
pub const PROCESSES: &str = "\
1 (init) S 0 1 1 0 -1 4194560 10 20 0 0 5 6 0 0 20 0 1 0 2 1000 100 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0 0 0 0 0 0 0 0
42 (bash) R 1 42 42 0 -1 4194304 11 21 0 0 7 8 0 0 20 0 1 0 3 2000 200 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0 0 0 0 0 0 0 0
77 (sshd) D 1 77 77 0 -1 4194304 12 22 0 0 9 4 0 0 20 0 1 0 4 3000 300 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0 0 0 0 0 0 0 0
";

/// The output of the process command for one core, listing `processes`.
pub fn process_sample(uptime: &str, processes: &str) -> Answer {
    Ok(format!(
        "{uptime}\ncpu 1 2 3 4 5 6 7 8 9 10\ncpu0 1 2 3 4 5 6 7 8 9 10\n=== processes\n{processes}"
    ))
}

/// The memory of a process with one mapping.
pub const MAPPING: &str = "\
55d0c0000000-55d0c0001000 r-xp 00000000 08:02 1234                       /usr/bin/true
Size:                  4 kB
Rss:                   4 kB
Swap:                  0 kB
VmFlags: rd ex mr mw me
";

/// What a healthy device answers to `command`.
///
/// # Panics
///
/// For a command the program is not known to run.
pub fn device_output(command: &str) -> String {
    if let Some(pids) = command
        .strip_prefix("for pid in ")
        .filter(|_| command.contains("/smaps"))
    {
        let pids = pids.split(';').next().expect("the process IDs");
        pids.split_whitespace()
            .map(|pid| format!("=== {pid}\n{MAPPING}"))
            .collect()
    } else if command == UPTIME_COMMAND {
        // Far more than in the samples: the constant value there would look like a restart as soon
        // as a test's clock has moved.
        "100000.00 1.00\n".to_owned()
    } else if command.contains("/etc/issue") {
        "Debian GNU/Linux 12 \\n \\l\n\n".to_owned()
    } else if command.contains("=== processes") {
        process_sample("1000.00 500.00", PROCESSES).expect("an output")
    } else if command.contains("/proc/meminfo") {
        sample().expect("an output")
    } else if command.starts_with("top -b") {
        "top - 03:04:05 up 16 min\n".to_owned()
    } else if command.contains("drop_caches") {
        // A read of a file answers nothing.
        String::new()
    } else {
        panic!("unknown device command: {command}")
    }
}

/// What one run of the program left behind.
pub struct Outcome {
    pub code: u8,
    pub out: String,
    pub err: String,
    /// The directories in the result directory, sorted.
    pub results: Vec<PathBuf>,
}

impl Outcome {
    /// The only result directory.
    pub fn result(&self) -> &Path {
        assert_eq!(self.results.len(), 1, "one result directory: {}", self.err);
        &self.results[0]
    }

    /// The lines of `sysStat.csv` in the only result directory.
    pub fn stat_lines(&self) -> Vec<String> {
        lines_of(&self.result().join("sysStat.csv"))
    }
}

pub fn lines_of(file: &Path) -> Vec<String> {
    let text = fs::read_to_string(file).expect("readable result file");
    text.lines().map(str::to_owned).collect()
}

/// A configuration that records this machine into `<dir>/result`.
pub fn local_config(dir: &Path) -> String {
    format!(
        "host:\n  connection: local\nresult_dir: {}\n",
        dir.join("result").display()
    )
}

/// A configuration that records an SSH host into `<dir>/result`.
pub fn ssh_config(dir: &Path) -> String {
    let result = dir.join("result");
    // An address for documentation, which no machine has.
    format!(
        "host:\n  name: 192.0.2.1\n  username: root\nresult_dir: {}\n",
        result.display()
    )
}

/// Writes the shell script `body` to `<dir>/bin/<name>`, ready to run; returns its path.
pub fn fake_program(dir: &Path, name: &str, body: &str) -> PathBuf {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("writable test directory");
    let file = bin.join(name);
    // A child writes it: a test that starts a program meanwhile would inherit a file opened here,
    // and running the script would fail with `Text file busy`.
    let status = Command::new("sh")
        .args(["-c", "printf '%s' \"$1\" > \"$0\" && chmod 755 \"$0\""])
        .arg(&file)
        .arg(format!("#!/bin/sh\n{body}\n"))
        .status()
        .expect("sh runs");
    assert!(status.success(), "cannot write {}", file.display());
    file
}

/// Runs the program with `args` as they are, without the program name.
pub fn run_args(args: &[&str], connect: Connect, clock: &FakeClock) -> (u8, String, String) {
    run_dlt(
        args,
        connect,
        &|_| panic!("no DLT messages are asked for"),
        clock,
    )
}

/// As [`run_args`], with the source of the DLT messages.
pub fn run_dlt(
    args: &[&str],
    connect: Connect,
    dlt: Dlt,
    clock: &FakeClock,
) -> (u8, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let args = std::iter::once("sysperf-recorder")
        .chain(args.iter().copied())
        .map(OsString::from);
    let code = run(
        args,
        System {
            connect,
            dlt,
            clock,
            out: &mut out,
            err: &mut err,
        },
    );
    (
        code,
        String::from_utf8(out).expect("UTF-8 output"),
        String::from_utf8(err).expect("UTF-8 errors"),
    )
}

/// Writes `config` to a file in `dir` and runs the program with `-c <file>` added to `args`;
/// the results are the directories in `<dir>/result`.
pub fn run_config(
    dir: &Path,
    config: &str,
    args: &[&str],
    connect: Connect,
    clock: &FakeClock,
) -> Outcome {
    let file = dir.join("config.yaml");
    fs::write(&file, config).expect("writable test directory");
    let file = file.to_str().expect("UTF-8 path");
    let mut all = args.to_vec();
    all.extend(["-c", file]);
    let (code, out, err) = run_args(&all, connect, clock);
    Outcome {
        code,
        out,
        err,
        results: directories(&dir.join("result")),
    }
}

/// Records `base_load` into `<dir>/result` from a fake device.
pub fn record(dir: &Path, args: &[&str], device: &FakeDevice, clock: &FakeClock) -> Outcome {
    let mut all = vec!["test", "base_load"];
    all.extend(args);
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(device.clone()))
    };
    run_config(dir, &local_config(dir), &all, &connect, clock)
}

pub fn directories(parent: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .map(|entry| entry.expect("readable directory").path())
        .collect();
    found.sort();
    found
}
