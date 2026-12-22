//! Runs the built program in a process group of its own, to send it signals or limit its files.
//! A test target that starts it declares this file next to `support`, so that no other compiles it.

// No test target uses every helper.
#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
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

/// The running program; dropping it kills its process group.
pub struct Program(Option<Child>);

impl Program {
    /// Starts `test base_load` with `args` in `dir`, recording this machine into `<dir>/result`.
    /// `before` is shell text run first, such as a `trap`.
    pub fn start(dir: &Path, before: &str, args: &[&str]) -> Self {
        fs::write(dir.join("config.yaml"), local_config(dir)).expect("writable test directory");
        // `env` takes back signals the test run ignores, as under `nohup`.
        let child = Command::new("env")
            .args(["--default-signal=INT,TERM,HUP", "sh", "-c"])
            .arg(format!("{before} exec \"$0\" \"$@\""))
            .arg(env!("CARGO_BIN_EXE_sysperf-recorder"))
            .args(["test", "base_load"])
            .args(args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .expect("the built program runs");
        Self(Some(child))
    }

    /// Sends `signal` to the program's process group, as a terminal does.
    pub fn signal(&self, signal: Signal) {
        let child = self.0.as_ref().expect("a running program");
        kill_process_group(Pid::from_child(child), signal).expect("the program can be signalled");
    }

    /// Waits for the program to end.
    pub fn end(mut self) -> Output {
        until("the program ends", || {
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
pub fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < LIMIT, "not in time: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Puts a `cat` that runs the shell text `body` into `<dir>/bin`; returns the shell text that puts
/// it first in `PATH`.
pub fn fake_cat(dir: &Path, body: &str) -> String {
    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("writable test directory");
    let file = bin.join("cat");
    fs::write(&file, format!("#!/bin/sh\n{body}\n")).expect("writable test directory");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("own file");
    format!("PATH='{}':\"$PATH\";", bin.display())
}
