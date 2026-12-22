//! Records one run into its result directory: names, columns and timing.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::device_connection::{ConnectionError, DeviceConnection};
use crate::proc_data::{CpuSample, ProcDataError};

/// Time from one CPU sample to the next.
const INTERVAL: Duration = Duration::from_secs(4);

/// Reads the uptime and the cpu lines in one go, so that they belong together.
const SAMPLE_COMMAND: &str = "cat /proc/uptime && grep '^cpu' /proc/stat";

/// The column names of the Python tool's `sysStat.csv`; the second `idle` is the counter.
const HEADER: &str = "host_time;marker;uptime;idle;idle_proc;user;nice;system;idle;iowait;irq;\
                      softirq;steal;guest;guest_nice;\n";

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
    /// The sample command failed.
    #[error(transparent)]
    Connection(#[from] ConnectionError),
    /// The device answered with something that is no CPU sample.
    #[error("unexpected /proc data: {0}")]
    Sample(#[from] ProcDataError),
}

/// One recording in its own result directory.
pub struct CaptureSession<'a> {
    directory: PathBuf,
    connection: &'a mut dyn DeviceConnection,
    clock: &'a dyn Clock,
    stat_path: PathBuf,
    stat: File,
    previous: Option<CpuSample>,
}

impl<'a> CaptureSession<'a> {
    /// Creates the result directory `<result_dir>/<YYYYmmddHHMMSS>_<name>` and its
    /// `sysStat.csv` with the column names.
    ///
    /// @satisfies: REQ-CAP-001 -- response "a new directory named after its start time and its
    ///     recording name"
    ///
    /// # Errors
    ///
    /// [`CaptureError::Name`] for an empty name or one with `/`; [`CaptureError::File`] when the
    /// directory exists already or cannot be created.
    pub fn create(
        result_dir: &Path,
        name: &str,
        connection: &'a mut dyn DeviceConnection,
        clock: &'a dyn Clock,
    ) -> Result<Self, CaptureError> {
        if name.is_empty() || name.contains('/') {
            return Err(CaptureError::Name(name.to_owned()));
        }
        let start = clock.now().strftime("%Y%m%d%H%M%S");
        let directory = result_dir.join(format!("{start}_{name}"));
        fs::create_dir_all(result_dir).map_err(file_error(result_dir))?;
        // Fails on an existing directory, so that two recordings never mix.
        fs::create_dir(&directory).map_err(file_error(&directory))?;

        let stat_path = directory.join("sysStat.csv");
        let mut stat = File::create_new(&stat_path).map_err(file_error(&stat_path))?;
        stat.write_all(HEADER.as_bytes()) // @satisfies: REQ-CAP-002 -- response "give sysStat.csv the column names of the Python tool perf_capture" via HEADER
            .map_err(file_error(&stat_path))?;
        Ok(Self {
            directory,
            connection,
            clock,
            stat_path,
            stat,
            previous: None,
        })
    }

    /// The result directory of this recording.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Takes a CPU sample every 4 seconds, marked with `marker`, until `time` has passed. A
    /// sample that takes longer skips the times it missed.
    ///
    /// @satisfies: REQ-CAP-005 -- response "take a CPU sample every 4 seconds until the recording
    ///     time has passed"
    /// @satisfies: REQ-CAP-006 -- trigger "a CPU sample fails", response "end the recording with
    ///     an error and keep the rows already written"
    ///
    /// # Errors
    ///
    /// [`CaptureError`] when a sample fails; the recording ends there and keeps its rows.
    pub fn record_cyclic(&mut self, marker: &str, time: Duration) -> Result<(), CaptureError> {
        let start = self.clock.elapsed();
        let passed = |clock: &dyn Clock| clock.elapsed().saturating_sub(start);
        let mut next = Duration::ZERO;
        while next < time {
            self.clock.sleep(next.saturating_sub(passed(self.clock)));
            self.record_sample(marker)?;
            let due = passed(self.clock).as_nanos().div_ceil(INTERVAL.as_nanos());
            let due = INTERVAL.saturating_mul(u32::try_from(due).unwrap_or(u32::MAX));
            next = next.saturating_add(INTERVAL).max(due);
        }
        self.clock.sleep(time.saturating_sub(passed(self.clock)));
        Ok(())
    }

    /// Takes one CPU sample and writes its row.
    ///
    /// @satisfies: REQ-CAP-004 -- response "record in the column idle_proc the idle share of the
    ///     device since the previous CPU sample" via `CpuSample::idle_share_since`
    fn record_sample(&mut self, marker: &str) -> Result<(), CaptureError> {
        let time = self.clock.now();
        let sample = CpuSample::parse(&self.connection.execute(SAMPLE_COMMAND)?)?;
        let idle_share = self
            .previous
            .as_ref()
            .and_then(|previous| sample.idle_share_since(previous));
        self.write_row(time, marker, &sample, idle_share)?;
        self.previous = Some(sample);
        Ok(())
    }

    /// Writes a sample as one row; a value the device did not give is an empty field.
    ///
    /// @satisfies: REQ-CAP-003 -- response "one row of sysStat.csv that holds one field per column"
    fn write_row(
        &mut self,
        time: jiff::civil::DateTime,
        marker: &str,
        sample: &CpuSample,
        idle_share: Option<u8>,
    ) -> Result<(), CaptureError> {
        let field = |value: Option<u64>| value.map(|value| value.to_string()).unwrap_or_default();
        let mut fields = vec![
            time.strftime("%H:%M:%S").to_string(),
            marker.to_owned(),
            format!("{:.2}", sample.uptime),
            format!("{:.2}", sample.idle),
            field(idle_share.map(u64::from)),
        ];
        fields.extend(sample.counters.map(field));
        // Every field, the last one too, ends with a separator, as in the header.
        let row = format!("{};\n", fields.join(";"));
        // Unbuffered: a crash loses at most the sample being written.
        self.stat
            .write_all(row.as_bytes())
            .map_err(file_error(&self.stat_path))
    }
}

fn file_error(path: &Path) -> impl FnOnce(io::Error) -> CaptureError {
    let path = path.to_owned();
    |source| CaptureError::File { path, source }
}
