//! The built program with each scenario over each connection: local, SSH and ADB.
//!
//! The device commands run on this machine, with fake programs first in `PATH`, so that no test
//! restarts this machine or drops its page cache.

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;

use sysperf_recorder::ConnectOptions;
use tempfile::TempDir;

use crate::program;
use crate::support;

use program::Program;
use support::adb::{HEALTHY, calls, fake_adb};
use support::dlt::{RECEIVING, calls as dlt_calls, fake_dlt};
use support::ssh_server::{Reply, Setup, SshServer};
use support::{directories, fake_program, lines_of, local_config};

const TOP_TEXT: &str = "top - fake output";

#[derive(Clone, Copy, PartialEq)]
enum Connection {
    Local,
    Ssh,
    Adb,
}

#[derive(Clone, Copy, PartialEq)]
enum Scenario {
    BaseLoad,
    Short,
    Startup,
    TopCompare,
    FsreadStress,
}

impl Scenario {
    fn argument(self) -> &'static str {
        match self {
            Self::BaseLoad => "base_load",
            Self::Short => "short",
            Self::Startup => "startup",
            Self::TopCompare => "top_compare",
            Self::FsreadStress => "fsread_stress",
        }
    }

    fn recording_name(self) -> &'static str {
        match self {
            Self::BaseLoad => "BASE_LOAD",
            Self::Short => "SHORT",
            Self::Startup => "STARTUP",
            Self::TopCompare => "TOP_COMPARE",
            Self::FsreadStress => "FSREAD_STRESS",
        }
    }
}

/// Writes the fake programs of the device to `<dir>/bin`, the fake `adb` among them, and returns the
/// `PATH` that puts them first.
fn fake_device(dir: &Path) -> OsString {
    let here = dir.display();
    fake_program(
        dir,
        "cat",
        &format!(
            "if [ \"$*\" = /proc/meminfo ] && [ -e '{here}/bin/dlt-receive' ]; then\n\
             n=0; while [ ! -e '{here}/dlt.ready' ] && [ $n -lt 2000 ]; do sleep 0.01; n=$((n+1)); done\n\
             fi\n\
             if [ \"$*\" != /proc/uptime ]; then exec /bin/cat \"$@\"; fi\n\
             if [ -e '{here}/restarted' ]; then echo '5.00 5.00'; else echo '1000.00 500.00'; fi"
        ),
    );
    let reboot = fake_program(dir, "reboot", &format!(": > '{here}/restarted'"));
    fake_program(dir, "top", &format!("echo '{TOP_TEXT}'"));
    let note = format!("echo \"${{0##*/}}${{*:+ $*}}\" >> '{here}/device.log'");
    fake_program(dir, "sync", &note);
    fake_program(dir, "dd", &note);
    fake_program(dir, "tee", &format!("{note}\nexec /bin/cat > /dev/null"));
    // A restarting device takes the shell with it: no end line.
    fake_adb(
        dir,
        &format!(
            "case $command in *'\nreboot\n'*) '{}'; exit 1 ;; esac\n{HEALTHY}",
            reboot.display()
        ),
    );
    let mut path = dir.join("bin").into_os_string();
    path.push(":");
    path.push(env::var_os("PATH").expect("a PATH"));
    path
}

/// An SSH server whose commands run on this machine with `path` as `PATH`.
fn ssh_server(dir: &Path, path: OsString) -> SshServer {
    let reboot = dir.join("bin/reboot");
    SshServer::start(Setup {
        reply: Box::new(move |command, _| {
            if command == "reboot" {
                let status = Command::new(&reboot).status().expect("the fake reboot");
                assert!(status.success(), "the fake reboot succeeds");
                return Reply::Disconnect;
            }
            let output = Command::new("sh")
                .args(["-c", command])
                .env("PATH", &path)
                .output()
                .expect("sh runs");
            Reply::Output {
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                status: output.status.code().map_or(255, i32::unsigned_abs),
            }
        }),
        ..Setup::default()
    })
}

/// The fields of the rows of a result file, without its header.
fn rows(file: &Path) -> Vec<Vec<String>> {
    lines_of(file)
        .iter()
        .skip(1)
        .map(|row| row.split(';').map(str::to_owned).collect())
        .collect()
}

fn check(connection: Connection, scenario: Scenario, dlt: bool) {
    // Given: a device of fake programs, reached over the connection
    let dir = TempDir::new().expect("temporary directory");
    let dir = dir.path();
    let path = fake_device(dir);
    let mut fakes = vec!["reboot"];
    if dlt {
        fake_dlt(dir, ConnectOptions::default(), RECEIVING);
        fakes.push("dlt-receive");
    }
    // A real restart, and a real dlt-receive, must be out of reach.
    for fake in fakes {
        let found = Command::new("sh")
            .args(["-c", &format!("command -v {fake}")])
            .env("PATH", &path)
            .output()
            .expect("sh runs");
        assert_eq!(
            String::from_utf8_lossy(&found.stdout).trim_end(),
            dir.join("bin").join(fake).to_str().expect("UTF-8 path")
        );
    }
    let server = ssh_server(dir, path.clone());
    fs::create_dir(dir.join(".ssh")).expect("writable test directory");
    let known_hosts = server.known_hosts_line(server.host_key());
    fs::write(dir.join(".ssh/known_hosts"), known_hosts).expect("writable test directory");
    let config = match connection {
        Connection::Local => local_config(dir),
        Connection::Ssh => server.config(dir, ""),
        Connection::Adb => format!(
            "host:\n  connection: adb\nresult_dir: {}\n",
            dir.join("result").display()
        ),
    };
    let mut args = vec!["test", scenario.argument(), "-t", "1"];
    if scenario == Scenario::FsreadStress {
        args.extend(["--file", "/data/file"]);
    }
    if dlt {
        args.push("--dlt");
    }

    // When: the built program records the scenario
    let output = Program::start_as(dir, &config, &path, dir, &args).end();

    // Then: it succeeds and leaves one complete recording of that scenario
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{err}");
    let results = directories(&dir.join("result"));
    let [result] = results.as_slice() else {
        panic!("one result directory: {results:?}");
    };
    let name = result.file_name().expect("a name").to_string_lossy();
    assert_eq!(
        name.split_once('_').map(|(_, name)| name),
        Some(scenario.recording_name())
    );
    let mut files = vec![
        "sysStat.csv",
        "sysMem.csv",
        "sysProc.csv",
        "sysSmaps.csv",
        "testinfo.yaml",
        "test.log",
        "KPI_CpuLoad.txt",
        "KPI_MemoryUsage.txt",
        "KPI_ProcTop.txt",
        "KPI_MemoryTop_HeapTotal.txt",
        "KPI_MemoryTop_HeapDelta.txt",
        "KPI_MemoryTop_AnonTotal.txt",
        "KPI_MemoryTop_AnonDelta.txt",
        "KPI_MemoryTop_Total.txt",
        "CpuLoad2.txt",
        "CpuLoad2.png",
        "Memory.txt",
        "Memory.png",
        "report-memory-available.svg",
        "report-process-memory.svg",
        "report.md",
    ];
    let restarts = scenario == Scenario::Startup && connection != Connection::Local;
    if restarts {
        // The restarted device is up for 5 seconds; this machine for longer than 120.
        files.extend(["KPI_StartupTop_60.txt", "KPI_StartupTop_120.txt"]);
    }
    if scenario == Scenario::TopCompare {
        files.push("top.txt");
        let top = fs::read_to_string(result.join("top.txt")).expect("top.txt");
        assert!(top.contains(TOP_TEXT), "{top}");
    }
    if dlt {
        files.push("Startup_Log.dlt");
        let file = result.join("Startup_Log.dlt");
        assert_eq!(lines_of(&file), ["first last"]);
        let address = if connection == Connection::Ssh {
            "127.0.0.1"
        } else {
            "localhost"
        };
        assert_eq!(dlt_calls(dir), [format!("{address} -o {}", file.display())]);
        if connection == Connection::Adb {
            let forwards: Vec<_> = calls(dir)
                .into_iter()
                .filter(|call| call[0] == "forward")
                .collect();
            assert_eq!(
                forwards,
                [
                    ["forward", "--no-rebind", "tcp:3490", "tcp:3490"].as_slice(),
                    &["forward", "--remove", "tcp:3490"],
                ]
            );
        }
    }
    files.sort_unstable();
    let found: Vec<String> = directories(result)
        .iter()
        .map(|file| {
            file.file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(found, files);

    let memory_markers: &[&str] = if scenario == Scenario::Startup {
        &["Test_End"]
    } else {
        &["Test_End", "Test_Start"]
    };
    for (file, markers) in [
        ("sysStat.csv", &["Test_Main"][..]),
        ("sysMem.csv", &["Test_Main"][..]),
        ("sysProc.csv", &["Test_End", "Test_Start"][..]),
        ("sysSmaps.csv", memory_markers),
    ] {
        let used: BTreeSet<String> = rows(&result.join(file))
            .into_iter()
            .map(|row| row[1].clone())
            .collect();
        assert!(used.iter().eq(markers), "{file}: {used:?}");
    }

    let log = fs::read_to_string(result.join("test.log")).expect("test.log");
    let device = match connection {
        Connection::Local => "Device: this machine",
        Connection::Ssh => "Device: tester@127.0.0.1:",
        Connection::Adb => "Device: adb device",
    };
    assert!(log.contains(device), "{log}");
    assert!(log.contains("Recording ended"), "{log}");

    // Only a startup of another machine restarts it.
    assert_eq!(dir.join("restarted").exists(), restarts);
    let uptime = &rows(&result.join("sysStat.csv"))[0][2];
    assert_eq!(uptime, if restarts { "5.00" } else { "1000.00" });
    assert_eq!(
        err.contains("this machine is not restarted"),
        scenario == Scenario::Startup && connection == Connection::Local,
        "{err}"
    );

    let done = fs::read_to_string(dir.join("device.log")).unwrap_or_default();
    let done: BTreeSet<&str> = done.lines().collect();
    let reads: &[&str] = if scenario == Scenario::FsreadStress {
        &[
            "dd if=/data/file of=/dev/null bs=1048576",
            "sync",
            "tee /proc/sys/vm/drop_caches",
        ]
    } else {
        &[]
    };
    assert!(done.iter().eq(reads), "{done:?}");

    assert_eq!(!server.commands().is_empty(), connection == Connection::Ssh);
    assert_eq!(!calls(dir).is_empty(), connection == Connection::Adb);
}

/// A `top` that fails, over a device that gives no message on standard error: neither the program's
/// messages nor its files hold the output.
fn check_failed_top(connection: Connection, old_adb: bool) {
    let dir = TempDir::new().expect("temporary directory");
    let dir = dir.path();
    let path = fake_device(dir);
    fake_program(
        dir,
        "top",
        "echo '    7 root /opt/app --password=made-up-secret'; exit 1",
    );
    if old_adb {
        // Old devices run the command in a terminal, which mixes standard error into the output.
        fake_adb(dir, "exec sh -c \"$command\" 2>&1");
    }
    let server = ssh_server(dir, path.clone());
    fs::create_dir(dir.join(".ssh")).expect("writable test directory");
    let known_hosts = server.known_hosts_line(server.host_key());
    fs::write(dir.join(".ssh/known_hosts"), known_hosts).expect("writable test directory");
    let config = match connection {
        Connection::Local => local_config(dir),
        Connection::Ssh => server.config(dir, ""),
        Connection::Adb => format!(
            "host:\n  connection: adb\nresult_dir: {}\n",
            dir.join("result").display()
        ),
    };

    let args = ["test", "top_compare", "-t", "1"];
    let output = Program::start_as(dir, &config, &path, dir, &args).end();

    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains("command failed (exit status: 1)"), "{err}");
    let results = directories(&dir.join("result"));
    let [result] = results.as_slice() else {
        panic!("one result directory: {results:?}");
    };
    let folder = result.to_str().expect("UTF-8 path");
    let summary = Program::start_as(dir, &config, &path, dir, &["summary", folder]).end();
    let summary_err = String::from_utf8_lossy(&summary.stderr);
    assert_eq!(summary.status.code(), Some(0), "{summary_err}");
    for text in [
        err.into_owned(),
        summary_err.into_owned(),
        fs::read_to_string(result.join("test.log")).expect("test.log"),
        fs::read_to_string(result.join("report.md")).expect("report.md"),
    ] {
        assert!(!text.contains("made-up-secret"), "{text}");
    }
}

#[test]
fn a_failed_command_shows_no_output_over_any_connection() {
    for (connection, old_adb) in [
        (Connection::Local, false),
        (Connection::Ssh, false),
        (Connection::Adb, false),
        (Connection::Adb, true),
    ] {
        check_failed_top(connection, old_adb);
    }
}

macro_rules! combinations {
    ($($test:ident: $connection:ident $scenario:ident;)*) => {$(
        #[test]
        fn $test() {
            check(Connection::$connection, Scenario::$scenario, false);
        }
    )*};
}

combinations! {
    local_base_load: Local BaseLoad;
    local_short: Local Short;
    local_startup: Local Startup;
    local_top_compare: Local TopCompare;
    local_fsread_stress: Local FsreadStress;
    ssh_base_load: Ssh BaseLoad;
    ssh_short: Ssh Short;
    ssh_startup: Ssh Startup;
    ssh_top_compare: Ssh TopCompare;
    ssh_fsread_stress: Ssh FsreadStress;
    adb_base_load: Adb BaseLoad;
    adb_short: Adb Short;
    adb_startup: Adb Startup;
    adb_top_compare: Adb TopCompare;
    adb_fsread_stress: Adb FsreadStress;
}

#[test]
fn local_startup_with_dlt() {
    check(Connection::Local, Scenario::Startup, true);
}

#[test]
fn ssh_startup_with_dlt() {
    check(Connection::Ssh, Scenario::Startup, true);
}

#[test]
fn adb_startup_with_dlt() {
    check(Connection::Adb, Scenario::Startup, true);
}
