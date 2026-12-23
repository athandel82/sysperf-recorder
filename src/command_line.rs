//! Reads the arguments, runs the scenario, prints messages and sets the exit code.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum, value_parser};

use crate::capture_session::{CaptureError, CaptureSession, Clock};
use crate::configuration::{Configuration, ConfigurationError, Host};
use crate::device_connection::{ConnectionError, DeviceConnection};
use crate::kpi_summary::{SummaryError, summarise};

/// Connects to a device; [`crate::connect`] is the real one.
pub type Connect<'a> = &'a dyn Fn(&Host) -> Result<Box<dyn DeviceConnection>, ConnectionError>;

/// The device connection, clock and output streams a command uses.
pub struct System<'a> {
    /// Connects to the configured device.
    pub connect: Connect<'a>,
    /// The time source.
    pub clock: &'a dyn Clock,
    /// Standard output.
    pub out: &'a mut dyn Write,
    /// Standard error.
    pub err: &'a mut dyn Write,
}

/// Records CPU, memory and process data of a Linux device.
#[derive(Parser)]
#[command(name = "sysperf-recorder", version)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Record a scenario.
    Test {
        /// The scenario to run.
        scenario: Scenario,
        /// Recording name [default: the scenario name in capitals].
        #[arg(short, long)]
        name: Option<String>,
        /// Recording time in seconds [default: 360, or 40 for short].
        #[arg(short, long, value_parser = value_parser!(u64).range(1..))]
        time: Option<u64>,
        /// Configuration file.
        #[arg(short, long, default_value = "config.yaml")]
        config: PathBuf,
        /// Do not record the memory of the single processes.
        #[arg(long)]
        no_memory: bool,
    },
    /// Calculate the KPI files of a recording and write them into its directory.
    Summary {
        /// The result directory of the recording.
        directory: PathBuf,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Scenario {
    /// Record CPU, memory and processes while the device does its usual work.
    #[value(name = "base_load")]
    BaseLoad,
    /// As base_load, for a quick check.
    #[value(name = "short")]
    Short,
}

impl Scenario {
    fn default_recording_name(self) -> &'static str {
        match self {
            Self::BaseLoad => "BASE_LOAD",
            Self::Short => "SHORT",
        }
    }

    /// The recording time without `-t`.
    ///
    /// @satisfies: REQ-CLI-005 -- trigger "the scenario short is given without a recording time",
    ///     response "record base_load for 40 seconds"
    fn default_time(self) -> Duration {
        Duration::from_secs(match self {
            Self::BaseLoad => 360,
            Self::Short => 40,
        })
    }
}

/// Runs the command of `args`, which start with the program name, and returns the exit code:
/// 0 on success, 1 when the command failed, 2 for wrong arguments.
///
/// @satisfies: REQ-CLI-003 -- trigger "a command fails", response "exit with code 1 after printing
///     the cause as one line on standard error"
pub fn run(args: impl IntoIterator<Item = OsString>, system: System) -> u8 {
    let System {
        connect,
        clock,
        out,
        err,
    } = system;
    let outcome = match Arguments::try_parse_from(args) {
        Ok(Arguments {
            command:
                Command::Test {
                    scenario,
                    name,
                    time,
                    config,
                    no_memory,
                },
        }) => {
            let test = Test {
                scenario,
                name: name.unwrap_or_else(|| scenario.default_recording_name().to_owned()),
                time: time.map_or_else(|| scenario.default_time(), Duration::from_secs),
                process_memory: !no_memory,
            };
            run_scenario(&test, &config, connect, clock, out)
        }
        Ok(Arguments {
            command: Command::Summary { directory },
        }) => run_summary(&directory, out),
        Err(usage) if usage.use_stderr() => {
            // A failed write to `err` is ignored: nothing is left to report it to.
            let _ = write!(err, "{}", usage.render());
            return 2;
        }
        // Help and version.
        Err(help) => write!(out, "{}", help.render()).map_err(Failure::Output),
    };
    match outcome {
        Ok(()) => 0,
        Err(failure) => {
            let cause = failure.to_string().replace(['\r', '\n'], " ");
            // Ignored for the same reason as above.
            let _ = writeln!(err, "error: {cause}");
            1
        }
    }
}

/// Why a command failed.
#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error(transparent)]
    Configuration(#[from] ConfigurationError),
    #[error(transparent)]
    Connection(#[from] ConnectionError),
    #[error(transparent)]
    Capture(#[from] CaptureError),
    #[error(transparent)]
    Summary(#[from] SummaryError),
    #[error("cannot write the output: {0}")]
    Output(std::io::Error),
}

/// What the `test` command records.
struct Test {
    scenario: Scenario,
    /// The recording name.
    name: String,
    /// The recording time.
    time: Duration,
    /// Whether the snapshots hold the memory of the single processes.
    process_memory: bool,
}

/// Records the phases of base_load: a snapshot, the recording time and a snapshot. The device does
/// its usual work, so there is nothing to start on it.
///
/// @satisfies: REQ-CLI-004 -- response "record base_load as a snapshot marked Test_Start, the
///     recording time marked Test_Main and a snapshot marked Test_End"
/// @satisfies: REQ-CLI-006 -- trigger "process memory is excluded", response "skip the process
///     memory samples of the scenario" via `record_snapshot(false)`
fn record_base_load(session: &mut CaptureSession, test: &Test) -> Result<(), CaptureError> {
    session.mark("Test_Start")?;
    session.record_snapshot(test.process_memory)?;
    session.mark("Test_Main")?;
    session.record_cyclic(test.time)?;
    session.mark("Test_End")?;
    session.record_snapshot(test.process_memory)
}

/// Records a scenario and prints where the result is.
///
/// @satisfies: REQ-CLI-001 -- response "record the named scenario under the given recording name
///     and for the given recording time" via `CaptureSession::create` and `record_cyclic`
fn run_scenario(
    test: &Test,
    config: &Path,
    connect: Connect,
    clock: &dyn Clock,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let configuration = Configuration::load(config)?;
    let mut connection = connect(&configuration.host)?;
    let device = configuration.host.to_string();
    let mut session = CaptureSession::create(
        &configuration.result_dir,
        &test.name,
        &device,
        connection.as_mut(),
        clock,
    )?;
    let directory = session.directory().to_owned();
    let recorded = session
        .record_test_info()
        .and_then(|()| match test.scenario {
            Scenario::BaseLoad | Scenario::Short => record_base_load(&mut session, test),
        });
    let recorded = session.close(recorded);
    // Printed after a failed recording too: the rows written so far are there.
    let printed = writeln!(out, "{}", directory.display()); // @satisfies: REQ-CLI-002 -- response "print the path of its result directory"

    recorded?;
    printed.map_err(Failure::Output)
}

/// Summarises a recording and prints where its KPI files are.
///
/// @satisfies: REQ-CLI-007 -- trigger "the summary command is given", response "print the path of
///     each KPI file written for the named result directory"
fn run_summary(directory: &Path, out: &mut dyn Write) -> Result<(), Failure> {
    for file in summarise(directory)? {
        writeln!(out, "{}", file.display()).map_err(Failure::Output)?;
    }
    Ok(())
}
