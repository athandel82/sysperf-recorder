//! Runs the built program in a process group of its own, to send it signals or limit its files.
//! A test target that starts it declares this file next to `support`, so that no other compiles it.

// No test target uses every helper.
#![allow(dead_code)]

use std::ffi::OsStr;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};

use crate::support::local_config;

/// The longest a test waits for the program or a file: long enough for a loaded machine, and
/// shorter than the hanging commands of the tests, which would else end by themselves.
const LIMIT: Duration = Duration::from_secs(30);

/// The built program with `args`, run in `dir` in a process group of its own.
fn command(dir: &Path, before: &str, args: &[&str]) -> Command {
    // `env` takes back signals the test run ignores, as under `nohup`.
    let mut command = Command::new("env");
    command
        .args(["--default-signal=INT,TERM,HUP", "sh", "-c"])
        .arg(format!("{before} exec \"$0\" \"$@\""))
        .arg(env!("CARGO_BIN_EXE_sysperf-recorder"))
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    command
}

/// The running program; dropping it kills its process group.
pub struct Program(Option<Child>);

impl Program {
    /// Starts `test <scenario>` with `args` in `dir`, recording this machine into `<dir>/result`.
    /// `before` is shell text run first, such as a `trap`.
    pub fn start(dir: &Path, before: &str, scenario: &str, args: &[&str]) -> Self {
        fs::write(dir.join("config.yaml"), local_config(dir)).expect("writable test directory");
        let mut all = vec!["test", scenario];
        all.extend(args);
        Self::spawn(&mut command(dir, before, &all))
    }

    /// Starts the program with `args` in `dir`, with `config` as its `config.yaml`, `path` as its
    /// `PATH` and `home` as its `HOME`.
    pub fn start_as(dir: &Path, config: &str, path: &OsStr, home: &Path, args: &[&str]) -> Self {
        fs::write(dir.join("config.yaml"), config).expect("writable test directory");
        Self::spawn(command(dir, "", args).env("PATH", path).env("HOME", home))
    }

    fn spawn(command: &mut Command) -> Self {
        Self(Some(command.spawn().expect("the built program runs")))
    }

    /// Sends `signal` to the program's process group, as a terminal does.
    pub fn signal(&self, signal: Signal) {
        let child = self.0.as_ref().expect("a running program");
        kill_process_group(Pid::from_child(child), signal).expect("the program can be signalled");
    }

    /// Waits for the program to end.
    pub fn end(self) -> Output {
        self.end_within(LIMIT)
    }

    /// Waits for the program to end, at most `limit`.
    pub fn end_within(mut self, limit: Duration) -> Output {
        until_within("the program ends", limit, || {
            let child = self.0.as_mut().expect("a running program");
            child.try_wait().expect("a child").is_some()
        });
        let child = self.0.take().expect("a running program");
        child.wait_with_output().expect("the output")
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            // Fails only when the group has ended.
            let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
            let _ = child.wait();
        }
    }
}

/// Waits until `done`.
///
/// # Panics
///
/// When that takes longer than 30 seconds.
pub fn until(what: &str, done: impl FnMut() -> bool) {
    until_within(what, LIMIT, done);
}

fn until_within(what: &str, limit: Duration, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < limit, "not in time: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// The shell text that puts the directory of `program` first in `PATH`.
pub fn first_in_path(program: &Path) -> String {
    let bin = program.parent().expect("a program in a directory");
    format!("PATH='{}':\"$PATH\";", bin.display())
}
