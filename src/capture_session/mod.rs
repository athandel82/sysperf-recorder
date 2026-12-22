//! Records one run into its result directory: names, columns, timing, description and log.

mod csv_file;
mod recording_log;
mod schedule;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::device_connection::{ConnectionError, DeviceConnection};
use crate::proc_data::{CpuSample, MemorySample, ProcDataError, ProcessSample, ProcessStat};
use csv_file::CsvFile;
use recording_log::{Level, RecordingLog};
use schedule::Schedule;

/// Time from one CPU and memory sample to the next.
const INTERVAL: Duration = Duration::from_secs(4);

/// Time from one process sample of the recording time to the next.
const PROCESS_INTERVAL: Duration = Duration::from_secs(20);

/// Time of the first process sample of the recording time: the middle of an interval.
const PROCESS_OFFSET: Duration = Duration::from_secs(10);

/// Reads the uptime, the cpu lines and the memory in one go, so that they belong together.
const SAMPLE_COMMAND: &str = "cat /proc/uptime && grep '^cpu' /proc/stat && cat /proc/meminfo";

/// Reads the uptime, the cpu lines and every process. `cat` exits with 1 when a process ended
/// meanwhile; any other failure fails the command.
const PROCESS_COMMAND: &str = "cat /proc/uptime && grep '^cpu' /proc/stat && echo '=== processes' \
                               && { cat /proc/[0-9]*/stat 2>/dev/null || [ $? -eq 1 ]; }";

/// Reads the device's description of its software, if it has one.
const ISSUE_COMMAND: &str = "if [ -r /etc/issue ]; then cat /etc/issue; fi";

/// The column names of the Python tool's `sysStat.csv`; the second `idle` is the counter.
const STAT_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;user;nice;system;idle;iowait;irq;\
                           softirq;steal;guest;guest_nice;";

/// The column names of the Python tool's `sysMem.csv`.
const MEMORY_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;MemTotal;MemFree;MemAvailable;Buffers;Cached;SwapCached;Active;Inactive;\
                             Active_anon;Inactive_anon;Active_file;Inactive_file;Unevictable;Mlocked;SwapTotal;SwapFree;Dirty;Writeback;AnonPages;Mapped;Shmem;Slab;SReclaimable;SUnreclaim;KernelStack;PageTables;\
                             NFS_Unstable;Bounce;WritebackTmp;CommitLimit;Committed_AS;VmallocTotal;VmallocUsed;VmallocChunk;\
                             Unknown_1;Unknown_2;Unknown_3;Unknown_4;Unknown_5;Unknown_6;Unknown_7;Unknown_8;Unknown_9;Unknown_10;\
                             Unknown_11;Unknown_12;Unknown_13;Unknown_14;Unknown_15;Unknown_16;Unknown_17;Unknown_18;Unknown_19;Unknown_20;";

/// The column names of the Python tool's `sysProc.csv`.
const PROCESS_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;pid;comm;state;ppid;pgrp;session;tty_nr;tpgid;flags;\
                              minflt;cminflt;majflt;cmajflt;utime;stime;cutime;cstime;priority;nice;num_threads;itrealvalue;\
                              starttime;vsize;rss;rsslim;startcode;endcode;startstack;kstkesp;kstkeip;signal;blocked;\
                              sigignore;sigcatch;wchan;nswap;cnswap;exit_signal;processor;rt_priority;policy;\
                              delayacct_blkio_ticks;guest_time;cguest_time;start_data;end_data;start_brk;arg_start;arg_end;\
                              env_start;env_end;exit_code;";

/// The columns all CSV files start with: `host_time` to `idle_proc`.
const LEADING_COLUMNS: usize = 5;

/// The time source of a recording.
pub trait Clock {
    /// The local date and time.
    fn now(&self) -> jiff::civil::DateTime;
    /// Monotonic time since any fixed point.
    fn elapsed(&self) -> Duration;
    /// Waits for `time`.
    fn sleep(&self, time: Duration);
}

/// The clock of the machine the program runs on.
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    /// A clock whose [`Clock::elapsed`] counts from now.
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> jiff::civil::DateTime {
        jiff::Zoned::now().datetime()
    }

    fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    fn sleep(&self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// A recording failed; rows written before are kept.
#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    /// The recording name is empty or contains `/`.
    #[error("invalid recording name '{0}': it must not be empty or contain '/'")]
    Name(String),
    /// A result directory or file cannot be created or written.
    #[error("{}: {source}", path.display())]
    File {
        /// The directory or file.
        path: PathBuf,
        /// The system's cause.
        source: io::Error,
    },
    /// A device command failed.
    #[error(transparent)]
    Connection(#[from] ConnectionError),
    /// The device answered with something that is no CPU, memory or process
    /// sample.
    #[error("unexpected /proc data: {0}")]
    Sample(#[from] ProcDataError),
}

/// One recording in its own result directory.
pub struct CaptureSession<'a> {
    directory: PathBuf,
    name: String,
    /// The start time, as in the name of the result directory.
    start: String,
    connection: &'a mut dyn DeviceConnection,
    clock: &'a dyn Clock,
    stat: CsvFile,
    memory: CsvFile,
    processes: CsvFile,
    log: RecordingLog,
    marker: String,
    previous: Option<CpuSample>,
    /// The CPU sample of the previous process sample.
    previous_process: Option<CpuSample>,
}

/// The content of `testinfo.yaml`, in the order of the Python tool.
#[derive(Serialize)]
struct TestInfo<'a> {
    baseline: &'a str,
    test_name: &'a str,
    test_id: &'a str,
}

impl<'a> CaptureSession<'a> {
    /// Creates the result directory `<result_dir>/<YYYYmmddHHMMSS>_<name>` with `sysStat.csv`,
    /// `sysMem.csv` and `sysProc.csv`, which hold their column names, and `test.log`, which names
    /// `device`.
    ///
    /// @satisfies: REQ-CAP-001 -- response "a new directory named after its start time and its
    ///     recording name"
    ///
    /// # Errors
    ///
    /// [`CaptureError::Name`] for an empty name or one with `/`; [`CaptureError::File`] when the
    /// directory exists already or cannot be created, or a file cannot be written.
    pub fn create(
        result_dir: &Path,
        name: &str,
        device: &str,
        connection: &'a mut dyn DeviceConnection,
        clock: &'a dyn Clock,
    ) -> Result<Self, CaptureError> {
        if name.is_empty() || name.contains('/') {
            return Err(CaptureError::Name(name.to_owned()));
        }
        let start = clock.now().strftime("%Y%m%d%H%M%S").to_string();
        let directory = result_dir.join(format!("{start}_{name}"));
        fs::create_dir_all(result_dir).map_err(file_error(result_dir))?;
        // Fails on an existing directory, so that two recordings never mix.
        fs::create_dir(&directory).map_err(file_error(&directory))?;

        let stat = CsvFile::create(directory.join("sysStat.csv"), STAT_HEADER)?; // @satisfies: REQ-CAP-002 -- response "give sysStat.csv the column names of the Python tool perf_capture" via STAT_HEADER
        let memory = CsvFile::create(directory.join("sysMem.csv"), MEMORY_HEADER)?; // @satisfies: REQ-CAP-007 -- response "give sysMem.csv the column names of the Python tool perf_capture" via MEMORY_HEADER
        let processes = CsvFile::create(directory.join("sysProc.csv"), PROCESS_HEADER)?; // @satisfies: REQ-CAP-012 -- response "give sysProc.csv the column names of the Python tool perf_capture" via PROCESS_HEADER

        let log = RecordingLog::create(directory.join("test.log"))?;
        let mut session = Self {
            directory,
            name: name.to_owned(),
            start,
            connection,
            clock,
            stat,
            memory,
            processes,
            log,
            marker: String::new(),
            previous: None,
            previous_process: None,
        };
        let version = env!("CARGO_PKG_VERSION");
        session.note(Level::Info, &format!("sysperf-recorder {version}"))?;
        session.note(Level::Info, &format!("Recording: {name}"))?;
        session.note(Level::Info, &format!("Device: {device}"))?; // @satisfies: REQ-CAP-010 -- response "write the recorded device … to test.log, each with its time" via `note`
        Ok(session)
    }

    /// The result directory of this recording.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Sets the marker of the following rows and logs it.
    ///
    /// @satisfies: REQ-CAP-010 -- response "write … each marker … to test.log, each with its
    ///     time" via `note`
    ///
    /// # Errors
    ///
    /// [`CaptureError::File`] when the log cannot be written.
    pub fn mark(&mut self, marker: &str) -> Result<(), CaptureError> {
        marker.clone_into(&mut self.marker);
        self.note(Level::Info, &format!("Marker: {marker}"))
    }

    /// Writes `testinfo.yaml`: the baseline of the device, the recording name and the start time.
    ///
    /// @satisfies: REQ-CAP-009 -- response "write the recording name, the start time and the
    ///     baseline of the device to testinfo.yaml"
    ///
    /// # Errors
    ///
    /// [`CaptureError`] when the device cannot be asked or the file cannot be written.
    pub fn record_test_info(&mut self) -> Result<(), CaptureError> {
        let issue = self.connection.execute(ISSUE_COMMAND)?;
        let info = TestInfo {
            baseline: issue.split_whitespace().next().unwrap_or("unknown"),
            test_name: &self.name,
            test_id: &self.start,
        };
        let path = self.directory.join("testinfo.yaml");
        let text = serde_saphyr::to_string(&info)
            .map_err(|error| file_error(&path)(io::Error::other(error)))?;
        fs::write(&path, text).map_err(file_error(&path))
    }

    /// Takes a CPU sample and a memory sample every 4 seconds, and a process sample every 20
    /// seconds from the tenth on, until `time` has passed. Samples are taken one after the other;
    /// one that is late skips the times that passed meanwhile, and the log says how many.
    ///
    /// @satisfies: REQ-CAP-005 -- response "take a CPU sample and a memory sample every 4 seconds
    ///     until the recording time has passed"
    /// @satisfies: REQ-CAP-014 -- response "take a process sample every 20 seconds during the
    ///     recording time"
    /// @satisfies: REQ-CAP-006 -- trigger "a sample fails", response "end the recording with an
    ///     error and keep the rows already written"
    /// @satisfies: REQ-CAP-011 -- trigger "a sample takes so long that sampling times pass",
    ///     response "state the number of skipped samples in test.log" via `note_skipped`
    ///
    /// # Errors
    ///
    /// [`CaptureError`] when a sample fails; the recording ends there and keeps its rows.
    pub fn record_cyclic(&mut self, time: Duration) -> Result<(), CaptureError> {
        const FILES: &str = "sysStat.csv, sysMem.csv";
        const PROCESS_FILES: &str = "sysProc.csv";
        let start = self.clock.elapsed();
        let passed = |clock: &dyn Clock| clock.elapsed().saturating_sub(start);
        let mut samples = Schedule::new(Duration::ZERO, INTERVAL);
        let mut processes = Schedule::new(PROCESS_OFFSET, PROCESS_INTERVAL);
        while passed(self.clock) < time {
            // Both due at the same time: the CPU sample first.
            let of_processes = processes.next() < samples.next();
            let (schedule, files) = if of_processes {
                (&mut processes, PROCESS_FILES)
            } else {
                (&mut samples, FILES)
            };
            if schedule.next() >= time {
                break;
            }
            self.clock
                .sleep(schedule.next().saturating_sub(passed(self.clock)));
            if of_processes {
                self.record_snapshot()?;
            } else {
                self.record_sample()?;
            }
            let skipped = schedule.advance(passed(self.clock), time);
            self.note_skipped(skipped, files)?;
        }
        // Times that another sample ran over, up to the end of the recording time.
        self.note_skipped(samples.finish(time), FILES)?;
        self.note_skipped(processes.finish(time), PROCESS_FILES)?;
        self.clock.sleep(time.saturating_sub(passed(self.clock)));
        Ok(())
    }

    /// Takes one process sample and writes a row for each process, marked with the current marker.
    ///
    /// @satisfies: REQ-CAP-004 -- response "record in the column idle_proc of each CSV file the
    ///     idle share of the device since the previous sample in that file" via
    ///     `CpuSample::idle_share_since`
    ///
    /// # Errors
    ///
    /// [`CaptureError`] when the sample fails or cannot be written.
    pub fn record_snapshot(&mut self) -> Result<(), CaptureError> {
        let time = self.clock.now();
        let output = self.connection.execute(PROCESS_COMMAND)?;
        let sample = ProcessSample::parse(&output)?;
        let idle_share = self
            .previous_process
            .as_ref()
            .and_then(|previous| sample.cpu.idle_share_since(previous));
        let leading = leading_fields(time, &self.marker, &sample.cpu, idle_share);
        for process in &sample.processes {
            self.write_process_row(leading.clone(), process)?;
        }
        if sample.not_understood > 0 {
            let text = format!("Process lines not understood: {}", sample.not_understood);
            self.note(Level::Warning, &text)?;
        }
        self.previous_process = Some(sample.cpu);
        Ok(())
    }

    /// Ends the recording: logs its outcome and returns it.
    ///
    /// @satisfies: REQ-CAP-010 -- response "write … the outcome of the recording to test.log,
    ///     each with its time" via `note`
    ///
    /// # Errors
    ///
    /// The error of `outcome`; else [`CaptureError::File`] when the log cannot be written.
    pub fn close(mut self, outcome: Result<(), CaptureError>) -> Result<(), CaptureError> {
        let logged = match &outcome {
            Ok(()) => self.note(Level::Info, "Recording ended"),
            Err(error) => self.note(Level::Error, &format!("Recording failed: {error}")),
        };
        // A failure of the recording itself says more than one of the log.
        outcome.and(logged)
    }

    /// Logs that `skipped` samples of `files` were not taken, if any.
    fn note_skipped(&mut self, skipped: u128, files: &str) -> Result<(), CaptureError> {
        if skipped == 0 {
            return Ok(());
        }
        let text = format!("Samples skipped, the device answered too late: {skipped} ({files})");
        self.note(Level::Warning, &text)
    }

    fn note(&mut self, level: Level, message: &str) -> Result<(), CaptureError> {
        self.log.write(self.clock.now(), level, message)
    }

    /// Takes one CPU sample and one memory sample and writes their rows.
    ///
    /// @satisfies: REQ-CAP-004 -- response "record in the column idle_proc of each CSV file the
    ///     idle share of the device since the previous sample in that file" via
    ///     `CpuSample::idle_share_since`
    fn record_sample(&mut self) -> Result<(), CaptureError> {
        let time = self.clock.now();
        let output = self.connection.execute(SAMPLE_COMMAND)?;
        // Both are read before either row is written, so that the files stay in step.
        let cpu = CpuSample::parse(&output)?;
        let memory = MemorySample::parse(&output)?;
        let idle_share = self
            .previous
            .as_ref()
            .and_then(|previous| cpu.idle_share_since(previous));
        let leading = leading_fields(time, &self.marker, &cpu, idle_share);
        self.write_cpu_row(leading.clone(), &cpu)?;
        self.write_memory_row(leading, &memory)?;
        self.previous = Some(cpu);
        Ok(())
    }

    /// Writes a CPU sample as one row; a value the device did not give is an empty field.
    ///
    /// @satisfies: REQ-CAP-003 -- response "one row of sysStat.csv that holds one field per column"
    fn write_cpu_row(
        &mut self,
        mut fields: Vec<String>,
        sample: &CpuSample,
    ) -> Result<(), CaptureError> {
        fields.extend(sample.counters.map(field));
        self.stat.write_row(&fields)
    }

    /// Writes a process as one row of `sysProc.csv`; a field the kernel lacks is empty.
    ///
    /// @satisfies: REQ-CAP-013 -- response "one row of sysProc.csv whose columns hold the kernel
    ///     fields they are named after"
    fn write_process_row(
        &mut self,
        mut fields: Vec<String>,
        process: &ProcessStat,
    ) -> Result<(), CaptureError> {
        fields.push(process.pid.to_string());
        fields.push(process.name.clone());
        fields.extend_from_slice(process.fields());
        self.processes.write_row(&fields)
    }

    /// Writes a memory sample as one row; a column whose field the kernel lacks is empty.
    ///
    /// @satisfies: REQ-CAP-008 -- response "one row of sysMem.csv whose columns hold the kernel
    ///     fields they are named after"
    fn write_memory_row(
        &mut self,
        mut fields: Vec<String>,
        sample: &MemorySample,
    ) -> Result<(), CaptureError> {
        let columns = MEMORY_HEADER.split_terminator(';').skip(LEADING_COLUMNS);
        fields.extend(columns.map(|column| field(sample.value(kernel_field(column)))));
        self.memory.write_row(&fields)
    }
}

/// The fields `host_time`, `marker`, `uptime`, `idle` and `idle_proc` of a row.
fn leading_fields(
    time: jiff::civil::DateTime,
    marker: &str,
    sample: &CpuSample,
    idle_share: Option<u8>,
) -> Vec<String> {
    vec![
        time.strftime("%H:%M:%S").to_string(),
        marker.to_owned(),
        format!("{:.2}", sample.uptime),
        format!("{:.2}", sample.idle),
        field(idle_share.map(u64::from)),
    ]
}

fn field(value: Option<u64>) -> String {
    value.map(|value| value.to_string()).unwrap_or_default()
}

/// The name the kernel gives the field of a column of `sysMem.csv`.
fn kernel_field(column: &str) -> &str {
    match column {
        "Active_anon" => "Active(anon)",
        "Inactive_anon" => "Inactive(anon)",
        "Active_file" => "Active(file)",
        "Inactive_file" => "Inactive(file)",
        name => name,
    }
}

fn file_error(path: &Path) -> impl FnOnce(io::Error) -> CaptureError {
    let path = path.to_owned();
    |source| CaptureError::File { path, source }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn the_process_command_fails_unless_cat_ends_with_0_or_1() {
        for (status, success) in [(0, true), (1, true), (2, false), (137, false)] {
            // A shell function in place of `cat` for the processes only.
            let script = format!(
                "cat() {{ case $1 in /proc/uptime) command cat \"$@\";; *) return {status};; esac; }}
                 {PROCESS_COMMAND}"
            );

            let output = Command::new("sh")
                .args(["-c", &script])
                .output()
                .expect("a shell");

            assert_eq!(output.status.success(), success, "{status}");
        }
    }
}
