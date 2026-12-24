//! Reads the arguments, runs the scenario, prints messages and sets the exit code.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser, Subcommand, ValueEnum, value_parser};

use crate::clock::Clock;
use crate::configuration::{ComparisonLimits, Configuration, ConfigurationError, Host, Limits};
use crate::device_connection::{ConnectionError, DeviceConnection, DltReceiver, restart};
use crate::kpi_summary::{self, SummaryError, summarise};
use crate::recorder::{Activity, Recorder, RecorderError, check_target};

/// Connects to a device; [`crate::connect`] is the real one.
pub type Connect<'a> = &'a dyn Fn(&Host) -> Result<Box<dyn DeviceConnection>, ConnectionError>;

/// Gives the receiver of the DLT messages of a device; [`crate::dlt_receiver`] is the real one.
pub type Dlt<'a> = &'a dyn Fn(&Host) -> Result<Box<dyn DltReceiver>, ConnectionError>;

/// The device connection, clock and output streams a command uses.
pub struct System<'a> {
    /// Connects to the configured device.
    pub connect: Connect<'a>,
    /// Receives the DLT messages of the configured device.
    pub dlt: Dlt<'a>,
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
    /// Record a scenario and, after a successful recording, write its KPI files.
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
        /// File on the device that fsread_stress reads; only for that scenario.
        #[arg(short, long)]
        file: Option<String>,
        /// Record the DLT messages of the device with dlt-receive; only for startup.
        #[arg(long)]
        dlt: bool,
    },
    /// Calculate the KPI files of a recording and write them into its directory.
    Summary {
        /// The result directory of the recording.
        directory: PathBuf,
        /// Configuration file for the limits of the report [default: the default limits].
        #[arg(short, long)]
        config: Option<PathBuf>,
    },
    /// Write what got worse in a recording against an earlier one into its directory.
    Compare {
        /// The result directory of the earlier recording.
        before: PathBuf,
        /// The result directory of the later recording.
        after: PathBuf,
        /// Configuration file for the limits [default: the default limits].
        #[arg(short, long)]
        config: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Scenario {
    /// Record CPU, memory and processes while the device does its usual work.
    #[value(name = "base_load")]
    BaseLoad,
    /// As base_load, for a quick check.
    #[value(name = "short")]
    Short,
    /// Restart the device and record it from then on, as base_load (needs the right to reboot).
    #[value(name = "startup")]
    Startup,
    /// As base_load, and keep the output of the device's top for comparison.
    #[value(name = "top_compare")]
    TopCompare,
    /// As base_load, while the device reads a file from its storage again and again (needs root).
    #[value(name = "fsread_stress")]
    FsreadStress,
}

impl Scenario {
    fn default_recording_name(self) -> &'static str {
        match self {
            Self::BaseLoad => "BASE_LOAD",
            Self::Short => "SHORT",
            Self::Startup => "STARTUP",
            Self::TopCompare => "TOP_COMPARE",
            Self::FsreadStress => "FSREAD_STRESS",
        }
    }

    /// The recording time without `-t`.
    ///
    /// @satisfies: REQ-CLI-005 -- trigger "the scenario short is given without a recording time",
    ///     response "for 40 seconds"
    fn default_time(self) -> Duration {
        Duration::from_secs(match self {
            Self::BaseLoad | Self::Startup | Self::TopCompare | Self::FsreadStress => 360,
            Self::Short => 40,
        })
    }

    /// What runs on the device during the recording time, or the usage error when `file` is
    /// missing or not wanted.
    fn activity(self, file: Option<String>) -> Result<Activity, clap::Error> {
        let (kind, message) = match (self, file) {
            (Self::FsreadStress, Some(file)) => return Ok(Activity::ReadFile(file)),
            (Self::BaseLoad | Self::Short | Self::Startup, None) => return Ok(Activity::None),
            (Self::TopCompare, None) => return Ok(Activity::Top),
            (Self::FsreadStress, None) => (
                ErrorKind::MissingRequiredArgument,
                "the scenario fsread_stress needs --file <path on the device>",
            ),
            (_, Some(_)) => (
                ErrorKind::ArgumentConflict,
                "--file is only for the scenario fsread_stress",
            ),
        };
        Err(Arguments::command().error(kind, message))
    }
}

/// Runs the command of `args`, which start with the program name, and returns the exit code:
/// 0 on success, 1 when the command failed, 2 for wrong arguments.
///
/// @satisfies: REQ-CLI-003 -- trigger "a command fails", response "exit with code 1 after printing
///     the cause as one line on standard error"
pub fn run(args: impl IntoIterator<Item = OsString>, mut system: System) -> u8 {
    let parsed = Arguments::try_parse_from(args).and_then(|arguments| {
        let activity = match &arguments.command {
            Command::Test {
                scenario,
                dlt: true,
                ..
            } if *scenario != Scenario::Startup => {
                let message = "--dlt is only for the scenario startup";
                return Err(Arguments::command().error(ErrorKind::ArgumentConflict, message));
            }
            Command::Test { scenario, file, .. } => scenario.activity(file.clone())?,
            Command::Summary { .. } | Command::Compare { .. } => Activity::None,
        };
        Ok((arguments, activity))
    });
    let outcome = match parsed {
        Ok((
            Arguments {
                command:
                    Command::Test {
                        scenario,
                        name,
                        time,
                        config,
                        no_memory,
                        file: _,
                        dlt,
                    },
            },
            activity,
        )) => {
            let test = Test {
                scenario,
                activity,
                name: name.unwrap_or_else(|| scenario.default_recording_name().to_owned()),
                time: time.map_or_else(|| scenario.default_time(), Duration::from_secs),
                process_memory: !no_memory,
                dlt,
            };
            run_scenario(&test, &config, &mut system)
        }
        Ok((
            Arguments {
                command: Command::Summary { directory, config },
            },
            _,
        )) => summary(&directory, config.as_deref(), &mut system),
        Ok((
            Arguments {
                command:
                    Command::Compare {
                        before,
                        after,
                        config,
                    },
            },
            _,
        )) => compare(&before, &after, config.as_deref(), &mut system),
        Err(usage) if usage.use_stderr() => {
            // A failed write to `err` is ignored: nothing is left to report it to.
            let _ = write!(system.err, "{}", usage.render());
            return 2;
        }
        // Help and version.
        Err(help) => write!(system.out, "{}", help.render()).map_err(Failure::Output),
    };
    match outcome {
        Ok(()) => 0,
        Err(failure) => {
            let cause = failure.to_string().replace(['\r', '\n'], " ");
            // Ignored for the same reason as above.
            let _ = writeln!(system.err, "error: {cause}");
            1
        }
    }
}

/// Runs the `summary` command: writes the KPI files, judged by the limits of `config`, and prints
/// their paths.
fn summary(directory: &Path, config: Option<&Path>, system: &mut System) -> Result<(), Failure> {
    let limits = match config {
        Some(file) => Configuration::load(file)?.limits,
        None => Limits::default(),
    };
    let files = write_summary(directory, &limits, system)?;
    print_paths(&files, system.out)
}

/// Runs the `compare` command: writes the comparison, judged by the limits of `config`, and prints
/// its path, with the outcome as a note on standard error.
///
/// @satisfies: REQ-CLI-012 -- trigger "the compare command is given", response "print the path of
///     the comparison written for the two named result directories"
fn compare(
    before: &Path,
    after: &Path,
    config: Option<&Path>,
    system: &mut System,
) -> Result<(), Failure> {
    let (limits, worse) = match config {
        Some(file) => {
            let configuration = Configuration::load(file)?;
            (configuration.limits, configuration.comparison)
        }
        None => (Limits::default(), ComparisonLimits::default()),
    };
    let comparison = kpi_summary::compare(before, after, &limits, &worse)?;
    for note in &comparison.notes {
        // A failed write is ignored: the note is no reason to lose the comparison.
        let _ = writeln!(system.err, "note: {note}");
    }
    print_paths(&comparison.files, system.out)
}

/// Why a command failed.
#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error(transparent)]
    Configuration(#[from] ConfigurationError),
    #[error(transparent)]
    Connection(#[from] ConnectionError),
    #[error(transparent)]
    Recorder(#[from] RecorderError),
    #[error(transparent)]
    Summary(#[from] SummaryError),
    #[error("cannot write the output: {0}")]
    Output(std::io::Error),
}

/// What the `test` command records.
struct Test {
    /// The scenario.
    scenario: Scenario,
    /// What runs on the device during the recording time.
    activity: Activity,
    /// The recording name.
    name: String,
    /// The recording time.
    time: Duration,
    /// Whether the snapshots hold the memory of the single processes.
    process_memory: bool,
    /// Whether the DLT messages are recorded.
    dlt: bool,
}

/// Records the phases of a scenario: a snapshot, the recording time with the activity of the
/// scenario and a snapshot.
///
/// @satisfies: REQ-CLI-004 -- response "record every scenario as a snapshot marked Test_Start, the
///     recording time marked Test_Main and a snapshot marked Test_End"
/// @satisfies: REQ-CLI-006 -- trigger "a recording without process memory is requested",
///     response "skip the process memory samples of the scenario" via `record_snapshot(false)`
fn record_phases(recorder: &mut Recorder, test: &Test) -> Result<(), RecorderError> {
    recorder.mark("Test_Start")?;
    // Reading the memory takes seconds on a starting device and would slow its startup.
    recorder.record_snapshot(test.process_memory && test.scenario != Scenario::Startup)?;
    recorder.mark("Test_Main")?;
    recorder.record_cyclic(test.time, &test.activity)?;
    recorder.mark("Test_End")?;
    recorder.record_snapshot(test.process_memory)
}

/// Records a scenario, for `startup` after a restart of the device, prints where the result is and
/// writes the KPI files of a successful recording.
///
/// @satisfies: REQ-CLI-001 -- response "record the named scenario under the given recording name
///     and for the given recording time" via `Recorder::create` and `record_cyclic`
/// @satisfies: REQ-CLI-008 -- trigger "the scenario startup is given for an SSH or ADB device",
///     response "restart the device before the recording" via `restart`
/// @satisfies: REQ-CLI-009 -- trigger "the scenario startup is given for the machine the program
///     runs on", response "print a note on standard error that the machine is not restarted"
/// @satisfies: REQ-CLI-010 -- trigger "a recording ends without an error", response "write the KPI
///     files of the recording into its result directory" via `write_summary`
fn run_scenario(test: &Test, config: &Path, system: &mut System) -> Result<(), Failure> {
    let (connect, clock) = (system.connect, system.clock);
    let configuration = Configuration::load(config)?;
    let mut connection = connect(&configuration.host)?;
    // Before the restart: a missing program must not cost one.
    let receiver = test.dlt.then(|| (system.dlt)(&configuration.host));
    let receiver = receiver.transpose()?;
    if test.scenario == Scenario::Startup {
        match &configuration.host {
            Host::Local => {
                // A failed write is ignored: the note is no reason to lose the recording.
                let _ = writeln!(
                    system.err,
                    "note: this machine is not restarted; the recording starts now"
                );
            }
            host @ (Host::Ssh(_) | Host::Adb(_)) => {
                // Before the restart: a wrong name must not cost one.
                check_target(&configuration.result_dir, &test.name)?;
                connection = restart(connection, &|| connect(host), clock)?;
            }
        }
    }
    let device = configuration.host.to_string();
    let mut recorder = Recorder::create(
        &configuration.result_dir,
        &test.name,
        &device,
        connection.as_mut(),
        clock,
    )?;
    let directory = recorder.directory().to_owned();
    let receiving = receiver.map_or(Ok(()), |receiver| recorder.receive_dlt(receiver));
    let recorded = receiving
        .and_then(|()| recorder.record_test_info())
        .and_then(|()| record_phases(&mut recorder, test));
    let recorded = recorder.close(recorded);
    // Printed after a failed recording too: the rows written so far are there.
    let printed = writeln!(system.out, "{}", directory.display()); // @satisfies: REQ-CLI-002 -- response "print the path of its result directory"

    recorded?;
    printed.map_err(Failure::Output)?;
    write_summary(&directory, &configuration.limits, system)?;
    Ok(())
}

/// Writes the KPI files of a recording, prints the notes about them on standard error and returns
/// their paths.
///
/// @satisfies: REQ-CLI-011 -- response "print a note on standard error"
fn write_summary(
    directory: &Path,
    limits: &Limits,
    system: &mut System,
) -> Result<Vec<PathBuf>, Failure> {
    let summary = summarise(directory, limits)?;
    for note in &summary.notes {
        // A failed write is ignored: the note is no reason to lose the KPI files.
        let _ = writeln!(system.err, "note: {note}");
    }
    Ok(summary.files)
}

/// Prints where the KPI files are.
///
/// @satisfies: REQ-CLI-007 -- trigger "the summary command is given", response "print the path of
///     each KPI file written for the named result directory"
fn print_paths(files: &[PathBuf], out: &mut dyn Write) -> Result<(), Failure> {
    for file in files {
        writeln!(out, "{}", file.display()).map_err(Failure::Output)?;
    }
    Ok(())
}
