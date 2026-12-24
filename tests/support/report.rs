//! Result directories written as `recorder` writes them, with only the columns that `summary`
//! reads, so that a test can calculate by hand what the report says.

use std::fs;
use std::path::Path;

use super::kpi::summary;

/// Clock ticks per second and core.
const TICKS: f64 = 100.0;

/// A CPU sample and memory sample.
#[derive(Clone, Copy)]
pub struct System {
    pub uptime: f64,
    /// The CPU load of all cores since the previous sample, and its part that waits for the disk,
    /// in percent.
    pub load: f64,
    pub iowait: f64,
    /// Available memory and used swap in kB; the device has 1 000 000 kB and 500 000 kB swap.
    pub available: u64,
    pub swap: u64,
}

/// A process in a process sample.
#[derive(Clone)]
pub struct Task {
    pub pid: u32,
    pub name: String,
    /// CPU time in clock ticks.
    pub ticks: u64,
    /// Resident memory in pages.
    pub rss: String,
    /// When the process started, in clock ticks since the device started.
    pub start: u64,
}

pub fn task(pid: u32, name: &str, ticks: u64, rss: u64) -> Task {
    Task {
        pid,
        name: name.to_owned(),
        ticks,
        rss: rss.to_string(),
        start: 1,
    }
}

/// What a result directory holds.
pub struct Recording {
    pub system: Vec<System>,
    /// The process samples: uptime and processes.
    pub processes: Vec<(f64, Vec<Task>)>,
    /// The size of a page in kB; `None`: a recording without process memory.
    pub page_kb: Option<u64>,
    /// The process samples that have process memory.
    pub snapshots: Vec<usize>,
    /// The last lines of `test.log`, after the recording name.
    pub log: Vec<String>,
    pub cores: u32,
    /// The memory of the device in kB.
    pub total: u64,
}

/// The message of a successful end.
pub const ENDED: &str = "INFO     Recording ended";

impl Recording {
    /// `count` samples of an idle device, 4 s apart from uptime 1000 s on: load 10 %, 500 000 kB
    /// available, no swap used; a process sample every 20 s with one idle process.
    pub fn idle(count: usize) -> Self {
        let system = (0..count)
            .map(|i| System {
                uptime: 1000.0 + 4.0 * i as f64,
                load: 10.0,
                iowait: 0.0,
                available: 500_000,
                swap: 0,
            })
            .collect();
        let processes = (0..count.div_ceil(5))
            .map(|i| (1000.0 + 20.0 * i as f64, vec![task(1, "init", 5, 10)]))
            .collect();
        Self {
            system,
            processes,
            page_kb: Some(4),
            snapshots: vec![0],
            log: vec![ENDED.to_owned()],
            cores: 1,
            total: 1_000_000,
        }
    }

    /// As [`Recording::idle`], a startup recording: the samples begin at 20 s of uptime.
    pub fn startup(count: usize) -> Self {
        let mut recording = Self::idle(count);
        for sample in &mut recording.system {
            sample.uptime -= 980.0;
        }
        for (uptime, _) in &mut recording.processes {
            *uptime -= 980.0;
        }
        recording
    }

    /// Sets the load of each sample to 90 % where `busy` holds for its uptime, else to 10 %.
    pub fn busy_where(mut self, busy: impl Fn(f64) -> bool) -> Self {
        for sample in &mut self.system {
            sample.load = if busy(sample.uptime) { 90.0 } else { 10.0 };
        }
        self
    }

    /// Writes the result files into `directory`.
    pub fn write(&self, directory: &Path) {
        fs::create_dir_all(directory).expect("own directory");
        let write = |name: &str, text: String| {
            fs::write(directory.join(name), text).expect("own directory");
        };
        let mut stat =
            "host_time;marker;uptime;idle_proc;user;nice;system;idle;iowait;irq;softirq;steal\n"
                .to_owned();
        let mut memory =
            "marker;uptime;MemTotal;MemFree;MemAvailable;Buffers;Cached;SwapTotal;SwapFree\n"
                .to_owned();
        let (mut user, mut idle, mut wait, mut before) = (0_i64, 0_i64, 0_i64, None::<f64>);
        for sample in &self.system {
            if let Some(before) = before {
                let all = (sample.uptime - before) * TICKS * f64::from(self.cores);
                let busy = (all * sample.load / 100.0).round() as i64;
                let waiting = (all * sample.iowait / 100.0).round() as i64;
                user += busy - waiting;
                wait += waiting;
                idle += all.round() as i64 - busy;
            }
            before = Some(sample.uptime);
            let uptime = sample.uptime;
            let time = host_time(uptime);
            stat += &format!("{time};Test_Main;{uptime:.2};;{user};0;0;{idle};{wait};0;0;0\n");
            memory += &format!(
                "Test_Main;{uptime:.2};{};100000;{};0;0;500000;{}\n",
                self.total,
                sample.available,
                500_000 - sample.swap
            );
        }
        write("sysStat.csv", stat);
        write("sysMem.csv", memory);
        let mut processes = "marker;uptime;pid;comm;utime;stime;starttime;rss\n".to_owned();
        let mut smaps =
            "marker;uptime;ProcId;ProcName;Library;KernelPageSize;Total;Anonymous\n".to_owned();
        for (i, (uptime, tasks)) in self.processes.iter().enumerate() {
            for task in tasks {
                let (pid, name) = (task.pid, &task.name);
                processes += &format!(
                    "Test_Main;{uptime:.2};{pid};{name};{};0;{};{}\n",
                    task.ticks, task.start, task.rss
                );
                if let Some(page) = self.page_kb.filter(|_| self.snapshots.contains(&i)) {
                    let total = task.rss.parse::<u64>().unwrap_or(0) * page;
                    smaps += &format!(
                        "Test_Main;{uptime:.2};{pid};{name};[heap];{page};{total};{total}\n"
                    );
                }
            }
        }
        write("sysProc.csv", processes);
        write("sysSmaps.csv", smaps);
        let mut log = "2026-01-02 03:04:05 INFO     sysperf-recorder 0.1.0\n\
                       2026-01-02 03:04:05 INFO     Recording: TEST\n"
            .to_owned();
        for line in &self.log {
            log += &format!("2026-01-02 03:10:00 {line}\n");
        }
        write("test.log", log);
        write("testinfo.yaml", "baseline: Debian\n".to_owned());
    }

    /// Writes and summarises the recording; returns the report.
    pub fn report(&self, directory: &Path) -> String {
        self.write(directory);
        report_of(directory)
    }
}

/// The `host_time` of the CPU sample at `uptime`: the recording's clock counts the same seconds.
pub fn host_time(uptime: f64) -> String {
    let seconds = uptime as u64;
    let (hours, minutes) = (seconds / 3600 % 24, seconds / 60 % 60);
    format!("{hours:02}:{minutes:02}:{:02}", seconds % 60)
}

/// One output of `top` as `top.txt` holds it, with a first list that a report must not use.
/// `rows` are process IDs, each with its `%CPU`; every command line is `/usr/bin/cmd<pid>`.
pub fn top_output(uptime: f64, busybox: bool, idle: u32, rows: &[(u32, u32)]) -> String {
    let device = if busybox {
        format!("CPU:  12% usr   3% sys   0% nic {idle}% idle   0% io   0% irq   0% sirq")
    } else {
        format!("%Cpu(s): 12.0 us,  3.0 sy,  0.0 ni, {idle}.0 id,  0.0 wa")
    };
    let list = |rows: &[(u32, u32)]| {
        let mut list = if busybox {
            "  PID  PPID USER     STAT   VSZ %VSZ CPU %CPU COMMAND\n".to_owned()
        } else {
            "    PID USER      PR  NI    VIRT    RES    SHR S  %CPU  %MEM     TIME+ COMMAND\n"
                .to_owned()
        };
        for &(pid, cpu) in rows {
            list += &if busybox {
                format!("{pid:>5}     1 root     S <  1024   2%   0 {cpu:>3}% /usr/bin/cmd{pid}\n")
            } else {
                format!(
                    "{pid:>7} root  20  0  1024  400  300 S {cpu}.0 2.0 0:01.00 /usr/bin/cmd{pid}\n"
                )
            };
        }
        list
    };
    let first = list(&[(999, 99)]);
    format!(
        "=== {}\n{device}\n{first}\n{device}\n{}",
        host_time(uptime),
        list(rows)
    )
}

/// Summarises a result directory, which must succeed, and returns the report.
pub fn report_of(directory: &Path) -> String {
    let (code, _, err) = summary(directory);
    assert_eq!(code, 0, "{err}");
    fs::read_to_string(directory.join("report.md")).expect("a report")
}

/// The verdict line without its sentence.
pub fn verdict(report: &str) -> &str {
    report
        .lines()
        .find(|line| line.starts_with("**") && line.contains("** — "))
        .and_then(|line| line.split(" — ").next())
        .expect("a verdict")
}

/// The titles of the numbered findings.
pub fn findings(report: &str) -> Vec<&str> {
    report
        .lines()
        .filter_map(|line| {
            let (number, title) = line.split_once(". **")?;
            number.parse::<u32>().ok()?;
            title.trim_end().strip_suffix("**")
        })
        .collect()
}

/// The lines below the heading `heading` up to the next heading, without empty ones.
pub fn section<'r>(report: &'r str, heading: &str) -> Vec<&'r str> {
    report
        .lines()
        .skip_while(|line| line.trim_start_matches('#').trim() != heading)
        .skip(1)
        .take_while(|line| !line.starts_with('#'))
        .filter(|line| !line.is_empty())
        .collect()
}
