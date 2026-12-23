//! Records one run into its result directory: names, columns, timing, description and log.

mod activity;
mod block_file;
mod csv_file;
mod link;
mod recording_log;
mod schedule;

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use crate::clock::Clock;
use crate::device_connection::{ConnectionError, DeviceConnection, DltReceiver};
use crate::interrupt::Interrupted;
use crate::proc_data::{
    CpuSample, LibraryMemory, MemorySample, ProcDataError, ProcessMemory, ProcessSample,
    ProcessStat,
};
pub use activity::Activity;
use block_file::BlockFile;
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

/// Number of processes whose memory one command reads: one answer for all processes of a large
/// device would be too big and take too long.
const MEMORY_GROUP: usize = 20;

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

/// The column names of the Python tool's `sysSmaps.csv`.
const SMAPS_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;ProcId;ProcName;Library;Size;KernelPageSize;MMUPageSize;Rss;Pss;\
                            Shared_Clean;Shared_Dirty;Private_Clean;Private_Dirty;Referenced;Anonymous;LazyFree;AnonHugePages;\
                            ShmemHugePages;ShmemPmdMapped;Shared_Hugetlb;Private_Hugetlb;Swap;SwapPss;Locked;Total;";

/// The columns of `sysSmaps.csv` between the leading ones and the sizes: `ProcId`, `ProcName` and
/// `Library`.
const MAPPING_COLUMNS: usize = 3;

/// The files of a complete recording.
const RESULT_FILES: [&str; 6] = [
    "sysStat.csv",
    "sysMem.csv",
    "sysProc.csv",
    "sysSmaps.csv",
    "testinfo.yaml",
    "test.log",
];

/// The DLT messages, named as by the Python tool.
const DLT_FILE: &str = "Startup_Log.dlt";

/// The columns all CSV files start with: `host_time` to `idle_proc`.
const LEADING_COLUMNS: usize = 5;

/// A recording failed; rows written before are kept.
#[derive(Debug, thiserror::Error)]
pub enum RecorderError {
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
    /// An interrupt signal arrived.
    #[error(transparent)]
    Interrupted(#[from] Interrupted),
    /// A device command failed.
    #[error(transparent)]
    Connection(#[from] ConnectionError),
    /// The device did not answer again after a lost connection.
    #[error("no answer from the device for {limit:?}: {cause}")]
    Gone {
        /// The time allowed.
        limit: Duration,
        /// What the last attempt found; its text starts with the device.
        cause: ConnectionError,
    },
    /// The device has started anew, and its counters with it.
    #[error("the device restarted while the connection was lost")]
    Restarted,
    /// The device answered with something that is no CPU, memory or process
    /// sample.
    #[error("unexpected /proc data: {0}")]
    Sample(#[from] ProcDataError),
}

/// One recording in its own result directory.
pub struct Recorder<'a> {
    directory: PathBuf,
    name: String,
    /// The start time, as in the name of the result directory.
    start: String,
    connection: &'a mut dyn DeviceConnection,
    clock: &'a dyn Clock,
    stat: CsvFile,
    memory: CsvFile,
    processes: CsvFile,
    smaps: CsvFile,
    /// `top.txt`, once a comparison with top has started.
    top: Option<BlockFile>,
    /// Receives the DLT messages, once that has started.
    dlt: Option<Box<dyn DltReceiver>>,
    log: RecordingLog,
    marker: String,
    previous: Option<CpuSample>,
    /// The CPU sample of the previous process sample.
    previous_process: Option<CpuSample>,
    /// The CPU sample of the previous process memory sample.
    previous_memory: Option<CpuSample>,
    /// The uptime in the last CPU or process sample, and the time on `clock` right after its
    /// answer.
    last_uptime: Option<(f64, Duration)>,
}

/// The content of `testinfo.yaml`, in the order of the Python tool.
#[derive(Serialize)]
struct TestInfo<'a> {
    baseline: &'a str,
    test_name: &'a str,
    test_id: &'a str,
}

impl<'a> Recorder<'a> {
    /// Creates the result directory `<result_dir>/<YYYYmmddHHMMSS>_<name>` with `sysStat.csv`,
    /// `sysMem.csv`, `sysProc.csv` and `sysSmaps.csv`, which hold their column names, and
    /// `test.log`, which names `device`.
    ///
    /// @satisfies: REQ-REC-001 -- response "a new directory named after its start time and its
    ///     recording name"
    /// @satisfies: REQ-REC-022 -- trigger "a CSV file or test.log cannot be created", response
    ///     "remove the new result directory" via `remove_new`
    ///
    /// # Errors
    ///
    /// [`RecorderError::Name`] for an empty name or one with `/`; [`RecorderError::File`] when the
    /// directory exists already or cannot be created, or a file cannot be written; no new
    /// directory stays then.
    pub fn create(
        result_dir: &Path,
        name: &str,
        device: &str,
        connection: &'a mut dyn DeviceConnection,
        clock: &'a dyn Clock,
    ) -> Result<Self, RecorderError> {
        check_name(name)?;
        let start = clock.now().strftime("%Y%m%d%H%M%S").to_string();
        let directory = result_dir.join(format!("{start}_{name}"));
        fs::create_dir_all(result_dir).map_err(file_error(result_dir))?;
        // Fails on an existing directory, so that two recordings never mix.
        fs::create_dir(&directory).map_err(file_error(&directory))?;
        let mut created = Vec::new();
        Self::start(
            directory.clone(),
            &mut created,
            start,
            name,
            device,
            connection,
            clock,
        )
        .inspect_err(|_| remove_new(&directory, &created))
    }

    /// Creates the files in the new `directory`.
    fn start(
        directory: PathBuf,
        created: &mut Vec<PathBuf>,
        start: String,
        name: &str,
        device: &str,
        connection: &'a mut dyn DeviceConnection,
        clock: &'a dyn Clock,
    ) -> Result<Self, RecorderError> {
        let mut new_file = |name: &str| {
            let path = directory.join(name);
            let file = fs::File::create_new(&path).map_err(file_error(&path))?;
            created.push(path.clone());
            Ok::<_, RecorderError>((path, file))
        };
        let stat = CsvFile::create(new_file("sysStat.csv")?, STAT_HEADER)?; // @satisfies: REQ-REC-002 -- response "use in its CSV files the column names of the Python tool perf_capture" via STAT_HEADER

        let memory = CsvFile::create(new_file("sysMem.csv")?, MEMORY_HEADER)?; // @satisfies: REQ-REC-002 -- response "use in its CSV files the column names of the Python tool perf_capture" via MEMORY_HEADER

        let processes = CsvFile::create(new_file("sysProc.csv")?, PROCESS_HEADER)?; // @satisfies: REQ-REC-002 -- response "use in its CSV files the column names of the Python tool perf_capture" via PROCESS_HEADER

        let smaps = CsvFile::create(new_file("sysSmaps.csv")?, SMAPS_HEADER)?; // @satisfies: REQ-REC-002 -- response "use in its CSV files the column names of the Python tool perf_capture" via SMAPS_HEADER

        let log = RecordingLog::new(new_file("test.log")?);
        let mut recorder = Self {
            directory,
            name: name.to_owned(),
            start,
            connection,
            clock,
            stat,
            memory,
            processes,
            smaps,
            top: None,
            dlt: None,
            log,
            marker: String::new(),
            previous: None,
            previous_process: None,
            previous_memory: None,
            last_uptime: None,
        };
        let version = env!("CARGO_PKG_VERSION");
        recorder.note(Level::Info, &format!("sysperf-recorder {version}"))?;
        recorder.note(Level::Info, &format!("Recording: {name}"))?;
        recorder.note(Level::Info, &format!("Device: {device}"))?; // @satisfies: REQ-REC-010 -- response "write the recorded device … to test.log, each with its time" via `note`
        Ok(recorder)
    }

    /// The result directory of this recording.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Sets the marker of the following rows and logs it.
    ///
    /// @satisfies: REQ-REC-010 -- response "write … each marker … to test.log, each with its
    ///     time" via `note`
    ///
    /// # Errors
    ///
    /// [`RecorderError::File`] when the log cannot be written.
    pub fn mark(&mut self, marker: &str) -> Result<(), RecorderError> {
        marker.clone_into(&mut self.marker);
        self.note(Level::Info, &format!("Marker: {marker}"))
    }

    /// Writes `testinfo.yaml`: the baseline of the device, the recording name and the start time.
    ///
    /// @satisfies: REQ-REC-009 -- response "write the recording name, the start time and the
    ///     baseline of the device to testinfo.yaml"
    ///
    /// # Errors
    ///
    /// [`RecorderError`] when the device cannot be asked or the file cannot be written.
    pub fn record_test_info(&mut self) -> Result<(), RecorderError> {
        let (_, issue) = self.execute(ISSUE_COMMAND)?;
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

    /// Receives the DLT messages of the device with `receiver` into `Startup_Log.dlt` until
    /// [`Recorder::close`].
    ///
    /// # Errors
    ///
    /// [`RecorderError::Connection`] when that cannot be started.
    pub fn receive_dlt(&mut self, mut receiver: Box<dyn DltReceiver>) -> Result<(), RecorderError> {
        let started = receiver.start(&self.directory.join(DLT_FILE));
        self.dlt = Some(receiver);
        Ok(started?)
    }

    /// Takes a CPU sample and a memory sample every 4 seconds, and a process sample every 20
    /// seconds from the tenth on, until `time` has passed, and runs `activity` in between. Samples
    /// and activity run one after the other; a sample that is late skips the times that passed
    /// meanwhile, and the log says how many. A lost connection delays a sample in the same way,
    /// until the device answers again. A comparison with top creates `top.txt`, so a recording has
    /// at most one.
    ///
    /// @satisfies: REQ-REC-005 -- precondition "the recording time has not passed", response "take a
    ///     CPU sample and a memory sample every 4 seconds"
    /// @satisfies: REQ-REC-014 -- precondition "the recording time has not passed", response "take a
    ///     process sample every 20 seconds"
    /// @satisfies: REQ-REC-006 -- trigger "a sample fails", response "end the recording with an
    ///     error and keep the rows already written"
    /// @satisfies: REQ-REC-011 -- trigger "a sample or an activity takes so long that sampling times
    ///     pass", response "state the number of skipped samples in test.log" via `note_skipped`
    /// @satisfies: REQ-REC-024 -- precondition "no sample is due during the recording time of a
    ///     recording with file reads", response "repeatedly read the given file from the storage of
    ///     the device" via `activity::read_command`
    /// @satisfies: REQ-REC-025 -- trigger "a CPU sample has been taken during a comparison with top"
    ///     via `record_top`
    /// @satisfies: REQ-REC-019 -- trigger "an interrupt signal arrives during a recording",
    ///     response "end the recording with an error naming the signal and keep the rows already
    ///     written" via `Clock::sleep` and `DeviceConnection::execute`
    ///
    /// # Errors
    ///
    /// [`RecorderError`] when a sample or the activity fails, the device stays away or has restarted
    /// after a lost connection, or the DLT connection is lost after a message or cannot be made
    /// again; the recording ends there and keeps its rows.
    pub fn record_cyclic(
        &mut self,
        time: Duration,
        activity: &Activity,
    ) -> Result<(), RecorderError> {
        const FILES: &str = "sysStat.csv, sysMem.csv";
        const PROCESS_FILES: &str = "sysProc.csv";
        // Before the recording time starts: a slow storage must not take from it.
        if *activity == Activity::Top {
            let path = self.directory.join("top.txt");
            let file = fs::File::create_new(&path).map_err(file_error(&path))?;
            self.top = Some(BlockFile::new((path, file)));
        }
        let start = self.clock.elapsed();
        let passed = |clock: &dyn Clock| clock.elapsed().saturating_sub(start);
        let mut samples = Schedule::new(Duration::ZERO, INTERVAL);
        let mut processes = Schedule::new(PROCESS_OFFSET, PROCESS_INTERVAL);
        while passed(self.clock) < time {
            // Never both at once: every process time lies between two times of the other samples.
            let due = samples.next().min(processes.next());
            let of_processes = due == processes.next();
            let (schedule, files) = if of_processes {
                (&mut processes, PROCESS_FILES)
            } else {
                (&mut samples, FILES)
            };
            // The chosen schedule's time, so that the loop ends even if the choice above is wrong
            if schedule.next() >= time {
                break;
            }
            self.clock
                .sleep(schedule.next().saturating_sub(passed(self.clock)))?;
            let cpu_sample_time = if of_processes {
                self.record_process_sample()?;
                None
            } else {
                Some(self.record_sample()?)
            };
            if let Some(dlt) = &mut self.dlt {
                dlt.check()?;
            }
            // Before the activity: the first time of a kind that it runs over stays due. It is
            // taken late, or counted by `finish` if the recording time has passed by then. The
            // times after it are counted after the late sample, or by `finish`.
            let skipped = schedule.advance(passed(self.clock), time);
            self.note_skipped(skipped, files)?;
            match activity {
                Activity::None => {}
                Activity::ReadFile(path) => {
                    let command = activity::read_command(path);
                    let next_sample = samples.next().min(processes.next()).min(time);
                    while passed(self.clock) < next_sample {
                        self.execute(&command)?;
                    }
                }
                Activity::Top => {
                    if let Some(sample_time) = cpu_sample_time {
                        self.record_top(sample_time)?;
                    }
                }
            }
        }
        // Times that another sample ran over, up to the end of the recording time.
        self.note_skipped(samples.finish(time), FILES)?;
        self.note_skipped(processes.finish(time), PROCESS_FILES)?;
        self.clock.sleep(time.saturating_sub(passed(self.clock)))?;
        Ok(())
    }

    /// Runs `top` and appends its output to `top.txt`, after a line with the `host_time` of the CPU
    /// sample taken at `sample_time`.
    ///
    /// @satisfies: REQ-REC-025 -- response "write the output of the device's top command to top.txt"
    fn record_top(&mut self, sample_time: jiff::civil::DateTime) -> Result<(), RecorderError> {
        let (_, output) = self.execute(activity::TOP_COMMAND)?;
        let mut block = format!("=== {}\n{output}", sample_time.strftime("%H:%M:%S"));
        // The next heading needs a line of its own.
        if !block.ends_with('\n') {
            block.push('\n');
        }
        // In one write: a heading alone would look like an empty list of processes.
        if let Some(top) = &mut self.top {
            top.write(&block)?;
        }
        Ok(())
    }

    /// Takes a snapshot: one process sample and then, if `process_memory` is set, one process
    /// memory sample, both marked with the current marker and the time of the process sample, also
    /// when a lost connection lies between them.
    ///
    /// # Errors
    ///
    /// [`RecorderError`] when a sample fails or cannot be written.
    pub fn record_snapshot(&mut self, process_memory: bool) -> Result<(), RecorderError> {
        let (time, sample) = self.record_process_sample()?;
        if process_memory {
            self.record_process_memory(time, &sample)?;
        }
        Ok(())
    }

    /// Takes one process sample, writes a row for each process and returns the sample and its time.
    ///
    /// @satisfies: REQ-REC-004 -- response "record in the column idle_proc of each CSV file the
    ///     idle share of the device since the previous sample in that file" via
    ///     `CpuSample::idle_share_since`
    fn record_process_sample(
        &mut self,
    ) -> Result<(jiff::civil::DateTime, ProcessSample), RecorderError> {
        let (time, output) = self.execute(PROCESS_COMMAND)?;
        let answered = self.clock.elapsed();
        let sample = ProcessSample::parse(&output)?;
        self.last_uptime = Some((sample.cpu.uptime, answered));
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
        self.previous_process = Some(sample.cpu.clone());
        Ok((time, sample))
    }

    /// Reads the memory of the processes of `sample`, a group at a time, and writes its rows,
    /// which start as the rows of that sample do.
    ///
    /// @satisfies: REQ-REC-018 -- trigger "the memory of running processes cannot be read",
    ///     response "state the number of these processes in test.log"
    /// @satisfies: REQ-REC-004 -- response "record in the column idle_proc of each CSV file the
    ///     idle share of the device since the previous sample in that file" via
    ///     `CpuSample::idle_share_since`
    fn record_process_memory(
        &mut self,
        time: jiff::civil::DateTime,
        sample: &ProcessSample,
    ) -> Result<(), RecorderError> {
        let idle_share = self
            .previous_memory
            .as_ref()
            .and_then(|previous| sample.cpu.idle_share_since(previous));
        let leading = leading_fields(time, &self.marker, &sample.cpu, idle_share);
        let processes = processes_with_memory(&sample.processes);
        let mut unreadable = 0;
        for group in processes.chunks(MEMORY_GROUP) {
            let (_, output) = self.execute(&memory_command(group))?;
            let answer = ProcessMemory::parse(&output)?;
            // A missing process must not look like one that uses no memory.
            if !answer
                .iter()
                .map(|memory| memory.pid)
                .eq(group.iter().map(|(pid, _)| *pid))
            {
                let expected = "the memory of each process asked for";
                return Err(ProcDataError::new(expected, &output).into());
            }
            unreadable += answer.iter().filter(|memory| !memory.readable).count();
            for (memory, (_, name)) in answer.iter().zip(group) {
                self.write_memory_map_rows(&leading, name, memory)?;
            }
        }
        if unreadable > 0 {
            let count = processes.len();
            let text = format!("Process memory not readable: {unreadable} of {count} processes");
            self.note(Level::Warning, &text)?;
        }
        self.previous_memory = Some(sample.cpu.clone());
        Ok(())
    }

    /// Ends the recording: logs its outcome and returns it.
    ///
    /// @satisfies: REQ-REC-010 -- response "write … the outcome of the recording to test.log,
    ///     each with its time" via `note`
    ///
    /// # Errors
    ///
    /// The error of `outcome`; else [`RecorderError::Connection`] when receiving the DLT messages
    /// failed or cannot be ended; else [`RecorderError::File`] when a result file is missing or the
    /// log cannot be written.
    pub fn close(mut self, outcome: Result<(), RecorderError>) -> Result<(), RecorderError> {
        let stopped = self.dlt.as_mut().map_or(Ok(()), |dlt| dlt.stop());
        let outcome = outcome
            .and(stopped.map_err(Into::into))
            .and_then(|()| self.check_files());
        let logged = match &outcome {
            Ok(()) => self.note(Level::Info, "Recording ended"),
            Err(error) => self.note(Level::Error, &format!("Recording failed: {error}")),
        };
        // A failure of the recording itself says more than one of the log.
        outcome.and(logged)
    }

    /// Whether every file is still in the result directory.
    ///
    /// @satisfies: REQ-REC-021 -- trigger "a result file is missing at the end of a recording",
    ///     response "fail with an error naming the file"
    fn check_files(&self) -> Result<(), RecorderError> {
        for name in RESULT_FILES {
            let path = self.directory.join(name);
            fs::metadata(&path).map_err(file_error(&path))?;
        }
        if self.top.is_some() {
            let path = self.directory.join("top.txt");
            fs::metadata(&path).map_err(file_error(&path))?;
        }
        Ok(())
    }

    /// Logs that `skipped` samples of `files` were not taken, if any.
    fn note_skipped(&mut self, skipped: u128, files: &str) -> Result<(), RecorderError> {
        if skipped == 0 {
            return Ok(());
        }
        let text = format!("Samples skipped, their time had passed: {skipped} ({files})");
        self.note(Level::Warning, &text)
    }

    fn note(&mut self, level: Level, message: &str) -> Result<(), RecorderError> {
        self.log.write(self.clock.now(), level, message)
    }

    /// Takes one CPU sample and one memory sample, writes their rows and returns their time.
    ///
    /// @satisfies: REQ-REC-004 -- response "record in the column idle_proc of each CSV file the
    ///     idle share of the device since the previous sample in that file" via
    ///     `CpuSample::idle_share_since`
    fn record_sample(&mut self) -> Result<jiff::civil::DateTime, RecorderError> {
        let (time, output) = self.execute(SAMPLE_COMMAND)?;
        let answered = self.clock.elapsed();
        // Both are read before either row is written, so that the files stay in step.
        let cpu = CpuSample::parse(&output)?;
        self.last_uptime = Some((cpu.uptime, answered));
        let memory = MemorySample::parse(&output)?;
        let idle_share = self
            .previous
            .as_ref()
            .and_then(|previous| cpu.idle_share_since(previous));
        let leading = leading_fields(time, &self.marker, &cpu, idle_share);
        self.write_cpu_row(leading.clone(), &cpu)?;
        self.write_memory_row(leading, &memory)?;
        self.previous = Some(cpu);
        Ok(time)
    }

    /// Writes a CPU sample as one row; a value the device did not give is an empty field.
    ///
    /// @satisfies: REQ-REC-003 -- response "one row of sysStat.csv that holds one field per column"
    fn write_cpu_row(
        &mut self,
        mut fields: Vec<String>,
        sample: &CpuSample,
    ) -> Result<(), RecorderError> {
        fields.extend(sample.counters.map(field));
        self.stat.write_row(&fields)
    }

    /// Writes a process as one row of `sysProc.csv`; a field the kernel lacks is empty.
    ///
    /// @satisfies: REQ-REC-013 -- response "one row of sysProc.csv whose columns hold the kernel
    ///     fields they are named after"
    fn write_process_row(
        &mut self,
        mut fields: Vec<String>,
        process: &ProcessStat,
    ) -> Result<(), RecorderError> {
        fields.push(process.pid.to_string());
        fields.push(process.name.clone());
        fields.extend_from_slice(process.fields());
        self.processes.write_row(&fields)
    }

    /// Writes one row of `sysSmaps.csv` for each library of a process; a field no mapping of the
    /// library has is empty.
    ///
    /// @satisfies: REQ-REC-016 -- response "for each process and library of a process memory
    ///     sample, one row of sysSmaps.csv that holds the memory of all mappings of that library"
    ///     via `ProcessMemory::parse`
    fn write_memory_map_rows(
        &mut self,
        leading: &[String],
        name: &str,
        memory: &ProcessMemory,
    ) -> Result<(), RecorderError> {
        let row = |library: &LibraryMemory| {
            let mut fields = leading.to_vec();
            fields.push(memory.pid.to_string());
            fields.push(name.to_owned());
            fields.push(library.library.clone());
            let columns = SMAPS_HEADER
                .split_terminator(';')
                .skip(LEADING_COLUMNS + MAPPING_COLUMNS);
            fields.extend(columns.map(|column| match column {
                "Total" => field(library.total()),
                name => field(library.value(name)),
            }));
            fields
        };
        // In one write: the sum over a part of the libraries would be taken for the process.
        let rows: Vec<Vec<String>> = memory.libraries.iter().map(row).collect();
        self.smaps.write_rows(&rows)
    }

    /// Writes a memory sample as one row; a column whose field the kernel lacks is empty.
    ///
    /// @satisfies: REQ-REC-008 -- response "one row of sysMem.csv whose columns hold the kernel
    ///     fields they are named after"
    fn write_memory_row(
        &mut self,
        mut fields: Vec<String>,
        sample: &MemorySample,
    ) -> Result<(), RecorderError> {
        let columns = MEMORY_HEADER.split_terminator(';').skip(LEADING_COLUMNS);
        fields.extend(columns.map(|column| field(sample.value(kernel_field(column)))));
        self.memory.write_row(&fields)
    }
}

fn check_name(name: &str) -> Result<(), RecorderError> {
    if name.is_empty() || name.contains('/') {
        return Err(RecorderError::Name(name.to_owned()));
    }
    Ok(())
}

/// Checks, before a recording, what would make [`Recorder::create`] fail: the recording name,
/// and whether a directory with a name of that length can be created in `result_dir`, which is
/// created if it is missing.
///
/// # Errors
///
/// [`RecorderError::Name`] for an empty name or one with `/`; [`RecorderError::File`] when
/// `result_dir` or a directory in it cannot be created, for example because the name is too long.
pub fn check_target(result_dir: &Path, name: &str) -> Result<(), RecorderError> {
    check_name(name)?;
    fs::create_dir_all(result_dir).map_err(file_error(result_dir))?;
    // Only an attempt tells: permission bits say nothing about root or a read-only file system, and
    // the longest name differs between file systems. `.` and 13 digits are as long as a start time.
    let attempt = result_dir.join(format!(".{:013}_{name}", std::process::id()));
    fs::create_dir(&attempt)
        .and_then(|()| fs::remove_dir(&attempt))
        .map_err(file_error(&attempt))
}

/// The ID and the name of each process of a process sample that has memory of its own, each ID
/// once. An ID that is listed under two names gets none.
fn processes_with_memory(processes: &[ProcessStat]) -> Vec<(u32, &str)> {
    let mut found: Vec<(u32, &str)> = Vec::new();
    let mut places = HashMap::new();
    for process in processes.iter().filter(|process| process.has_memory()) {
        let place = *places.entry(process.pid).or_insert(found.len());
        match found.get_mut(place) {
            Some((_, name)) if *name != process.name => *name = "",
            Some(_) => {}
            None => found.push((process.pid, &process.name)),
        }
    }
    found
}

/// Reads the memory of the processes of `group`: for each a line `=== <pid>` and its `smaps`, then
/// `=== unreadable` when it is there but cannot be read, or `=== ended` when it has ended, so that
/// a part of its memory is not taken for all of it. The IDs are numbers, so nothing can be
/// injected. An exit status of 0 says that every process was tried.
fn memory_command(group: &[(u32, &str)]) -> String {
    let pids: Vec<String> = group.iter().map(|(pid, _)| pid.to_string()).collect();
    format!(
        // The kernel ends the text of a process that has ended but is not yet reaped like a
        // complete one, so `cat` succeeds: only a second read, which finds nothing, tells.
        "for pid in {}; do echo \"=== $pid\"; cat \"/proc/$pid/smaps\" 2>/dev/null; case $? in \
         0) read -r _ 2>/dev/null <\"/proc/$pid/smaps\" || echo '=== ended';; \
         1) if [ -e \"/proc/$pid\" ]; then echo '=== unreadable'; else echo '=== ended'; fi;; \
         *) exit 1;; esac; done",
        pids.join(" ")
    )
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

/// Removes the new files and, unless something else is in it, the directory.
fn remove_new(directory: &Path, created: &[PathBuf]) {
    for file in created {
        let _ = fs::remove_file(file);
    }
    let _ = fs::remove_dir(directory);
}

fn file_error(path: &Path) -> impl FnOnce(io::Error) -> RecorderError {
    let path = path.to_owned();
    |source| RecorderError::File { path, source }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn a_process_listed_twice_is_asked_once_and_named_unless_in_doubt() {
        // Names of the process 1, name it gets
        for (names, name) in [(["init", "init"], "init"), (["init", "b"], "")] {
            let line = |pid: u32, name: &str| {
                format!("{pid} ({name}) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1\n")
            };
            let text = format!(
                "1.0 1.0\ncpu 1 2 3 4\ncpu0 1\n=== processes\n{}{}{}",
                line(1, names[0]),
                line(2, "a"),
                line(1, names[1])
            );
            let sample = ProcessSample::parse(&text).expect("a valid sample");

            let found = processes_with_memory(&sample.processes);

            assert_eq!(found, [(1, name), (2, "a")], "{names:?}");
        }
    }

    #[test]
    fn a_new_directory_with_a_foreign_file_stays() {
        let directory = tempfile::TempDir::new().expect("temporary directory");
        let own = directory.path().join("sysStat.csv");
        let foreign = directory.path().join("notes");
        fs::write(&own, "").expect("writable test directory");
        fs::write(&foreign, "").expect("writable test directory");

        remove_new(directory.path(), std::slice::from_ref(&own));

        assert_eq!((own.exists(), foreign.exists()), (false, true));
    }

    #[test]
    fn the_memory_command_tells_readable_unreadable_and_ended_processes_apart() {
        // A process that is there, one that has ended but is not yet reaped, and one that is not.
        let own = std::process::id();
        let mut child = Command::new("true").spawn().expect("a process");
        let zombie = child.id();
        let stat = format!("/proc/{zombie}/stat");
        while !fs::read_to_string(&stat).expect("a child").contains(") Z ") {
            std::thread::yield_now();
        }
        let group = [(own, ""), (zombie, ""), (u32::MAX, "")];
        let there = format!("=== {own}\n");
        let unreaped = format!("=== {zombie}\n");
        let gone = format!("=== {}\n=== ended\n", u32::MAX);
        for (status, expected) in [
            (0, Some(format!("{there}{unreaped}=== ended\n{gone}"))),
            (
                1,
                Some(format!(
                    "{there}=== unreadable\n{unreaped}=== unreadable\n{gone}"
                )),
            ),
            (2, None),
            (137, None),
        ] {
            // A shell function in place of `cat`.
            let script = format!("cat() {{ return {status}; }}\n{}", memory_command(&group));

            let output = Command::new("sh")
                .args(["-c", &script])
                .output()
                .expect("a shell");

            let text = String::from_utf8_lossy(&output.stdout).into_owned();
            assert_eq!(
                output.status.success().then_some(text),
                expected,
                "{status}"
            );
        }
        child.wait().expect("the child");
    }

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
