//! The simulated device: its load, its memory and its `/proc` files, as pure functions of the
//! uptime `t` in hundredths of a second, which is also the clock tick (`USER_HZ` 100).

pub const CORES: u64 = 4;
/// `/proc/meminfo` in kB.
pub const MEM_TOTAL: u64 = 2_048_000;
/// The resident kB of the library each process with memory maps.
pub const LIBRARY_RSS: u64 = 1500;
const LIBRARY_ANONYMOUS: u64 = 40;
const MEM_FREE: u64 = 1_024_000;
const MEM_AVAILABLE: u64 = 1_536_000;
const GROWTH_LIMIT: u64 = 400_000;
const APP_START: u64 = 300;

/// The memory of a process besides the library, in kB.
pub struct Memory {
    pub heap_rss: u64,
    pub heap_swap: u64,
    pub anonymous: u64,
    grows: bool,
}

pub struct Process {
    pub pid: u32,
    pub name: &'static str,
    pub start: u64,
    /// (duration, percent of one core), repeated from the start of the process.
    load: &'static [(u64, u64)],
    /// `None`: a kernel thread.
    pub memory: Option<Memory>,
}

const fn memory(heap_rss: u64, heap_swap: u64, anonymous: u64, grows: bool) -> Option<Memory> {
    Some(Memory {
        heap_rss,
        heap_swap,
        anonymous,
        grows,
    })
}

const fn process(
    pid: u32,
    name: &'static str,
    start: u64,
    load: &'static [(u64, u64)],
    memory: Option<Memory>,
) -> Process {
    Process {
        pid,
        name,
        start,
        load,
        memory,
    }
}

pub const PROCESSES: [Process; 5] = [
    process(1, "init", 1, &[], memory(1000, 0, 500, false)),
    process(2, "kthreadd", 1, &[], None),
    process(
        200,
        "logger",
        150,
        &[(100, 10)],
        memory(4000, 0, 2000, false),
    ),
    process(
        300,
        "app",
        APP_START,
        &[(800, 20), (800, 120)],
        memory(20_000, 0, 30_000, true),
    ),
    process(
        400,
        "late_job",
        900,
        &[(100, 40)],
        memory(8000, 1000, 6000, false),
    ),
];

impl Process {
    pub fn started(&self, t: u64) -> bool {
        t >= self.start
    }

    /// The CPU time the process has used by `t`, in ticks.
    pub fn ticks(&self, t: u64) -> u64 {
        let cycle: u64 = self.load.iter().map(|(time, _)| time).sum();
        if cycle == 0 {
            return 0;
        }
        let age = t.saturating_sub(self.start);
        let per_cycle: u64 = self.load.iter().map(|(time, percent)| time * percent).sum();
        let mut left = age % cycle;
        let mut sum = age / cycle * per_cycle;
        for &(time, percent) in self.load {
            sum += left.min(time) * percent;
            left = left.saturating_sub(time);
        }
        sum / 100
    }

    pub fn system_ticks(&self, t: u64) -> u64 {
        self.ticks(t) / 4
    }

    pub fn user_ticks(&self, t: u64) -> u64 {
        self.ticks(t) - self.system_ticks(t)
    }
}

impl Memory {
    pub fn heap_rss_at(&self, t: u64) -> u64 {
        self.heap_rss + if self.grows { growth(t) } else { 0 }
    }
}

/// What `app` has allocated by `t`, in kB: 100 kB each second.
pub fn growth(t: u64) -> u64 {
    t.saturating_sub(APP_START).min(GROWTH_LIMIT)
}

/// The counters of the `cpu` line that are not 0, in ticks.
pub struct Cpu {
    pub user: u64,
    pub system: u64,
    pub iowait: u64,
    pub idle: u64,
}

pub fn cpu(t: u64) -> Cpu {
    let user = PROCESSES.iter().map(|one| one.user_ticks(t)).sum();
    let system = PROCESSES.iter().map(|one| one.system_ticks(t)).sum();
    let iowait = t * 5 / 100;
    let idle = (CORES * t).saturating_sub(user + system + iowait);
    Cpu {
        user,
        system,
        iowait,
        idle,
    }
}

pub fn mem_free(t: u64) -> u64 {
    MEM_FREE - growth(t)
}

pub fn mem_available(t: u64) -> u64 {
    MEM_AVAILABLE - growth(t)
}

/// Hundredths with two decimals.
fn hundredths(value: u64) -> String {
    format!("{}.{:02}", value / 100, value % 100)
}

pub fn uptime_file(t: u64) -> String {
    format!("{} {}\n", hundredths(t), hundredths(cpu(t).idle))
}

fn stat_file(t: u64) -> String {
    let all = cpu(t);
    let line = |name: &str, share: u64| {
        format!(
            "{name} {} 0 {} {} {} 0 0 0 0 0\n",
            all.user / share,
            all.system / share,
            all.idle / share,
            all.iowait / share
        )
    };
    let mut text = line("cpu ", 1);
    for core in 0..CORES {
        text.push_str(&line(&format!("cpu{core}"), CORES));
    }
    text + "intr 100000 0 0\nctxt 200000\nbtime 1700000000\nprocesses 400\n"
}

fn meminfo_file(t: u64) -> String {
    let fields = [
        ("MemTotal", MEM_TOTAL),
        ("MemFree", mem_free(t)),
        ("MemAvailable", mem_available(t)),
        ("Buffers", 51_200),
        ("Cached", 460_800),
        ("SwapCached", 100),
        ("Active", 400_000),
        ("Inactive", 300_000),
        ("Active(anon)", 200_000),
        ("Inactive(anon)", 50_000),
        ("Active(file)", 200_000),
        ("Inactive(file)", 250_000),
        ("Unevictable", 0),
        ("Mlocked", 0),
        ("SwapTotal", 524_288),
        ("SwapFree", 523_288),
        ("Zswap", 0),
        ("Zswapped", 0),
        ("Dirty", 16),
        ("Writeback", 0),
        ("AnonPages", 180_000),
        ("Mapped", 90_000),
        ("Shmem", 2000),
        ("KReclaimable", 30_000),
        ("Slab", 60_000),
        ("SReclaimable", 30_000),
        ("SUnreclaim", 30_000),
        ("KernelStack", 3000),
        ("PageTables", 4000),
        ("SecPageTables", 0),
        ("NFS_Unstable", 0),
        ("Bounce", 0),
        ("WritebackTmp", 0),
        ("CommitLimit", 1_548_288),
        ("Committed_AS", 600_000),
        ("VmallocTotal", 34_359_738_367),
        ("VmallocUsed", 20_000),
        ("VmallocChunk", 0),
        ("Percpu", 1000),
        ("HardwareCorrupted", 0),
        ("AnonHugePages", 0),
        ("ShmemHugePages", 0),
        ("ShmemPmdMapped", 0),
        ("FileHugePages", 0),
        ("FilePmdMapped", 0),
        ("Hugepagesize", 2048),
        ("Hugetlb", 0),
        ("DirectMap4k", 100_000),
        ("DirectMap2M", 2_000_000),
    ];
    fields
        .iter()
        .map(|(name, value)| format!("{name}: {value:>10} kB\n"))
        .collect()
}

/// `/proc/<pid>/stat` with its 52 fields.
fn process_stat_file(process: &Process, t: u64) -> String {
    // From field 3, `state`, on.
    let mut fields = vec![0; 50].iter().map(u64::to_string).collect::<Vec<_>>();
    let mut set = |number: usize, value: String| fields[number - 3] = value;
    set(3, "S".to_owned());
    set(4, u64::from(process.pid > 2).to_string());
    set(14, process.user_ticks(t).to_string());
    set(15, process.system_ticks(t).to_string());
    set(18, "20".to_owned());
    set(20, "1".to_owned());
    set(22, process.start.to_string());
    if process.memory.is_some() {
        set(23, "104857600".to_owned());
        set(24, "1000".to_owned());
    }
    format!("{} ({}) {}\n", process.pid, process.name, fields.join(" "))
}

/// A mapping of `smaps`, its values in kB.
fn mapping(address: &str, path: &str, rss: u64, swap: u64, anonymous: u64) -> String {
    let values = [
        ("Size", rss + swap),
        ("KernelPageSize", 4),
        ("MMUPageSize", 4),
        ("Rss", rss),
        ("Pss", rss),
        ("Shared_Clean", 0),
        ("Shared_Dirty", 0),
        ("Private_Clean", 0),
        ("Private_Dirty", anonymous),
        ("Referenced", rss),
        ("Anonymous", anonymous),
        ("LazyFree", 0),
        ("AnonHugePages", 0),
        ("ShmemPmdMapped", 0),
        ("Shared_Hugetlb", 0),
        ("Private_Hugetlb", 0),
        ("Swap", swap),
        ("SwapPss", swap),
        ("Locked", 0),
    ];
    let lines: String = values
        .iter()
        .map(|(name, value)| format!("{name}: {value:>10} kB\n"))
        .collect();
    format!("{address} rw-p 00000000 00:00 0 {path}\n{lines}VmFlags: rd wr mr mw me\n")
}

fn smaps_file(process: &Process, t: u64) -> String {
    let Some(memory) = &process.memory else {
        return String::new();
    };
    let heap = memory.heap_rss_at(t);
    let anonymous = memory.anonymous;
    mapping(
        "55d000000000-55d000100000",
        "[heap]",
        heap,
        memory.heap_swap,
        heap,
    ) + &mapping("7f0000000000-7f0000100000", "", anonymous, 0, anonymous)
        + &mapping(
            "7f1000000000-7f1000200000",
            "/usr/lib/libc.so.6",
            LIBRARY_RSS,
            0,
            LIBRARY_ANONYMOUS,
        )
}

/// The files of the device at `t`: each a relative path and its text.
pub fn files(t: u64) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = [
        ("proc/uptime", uptime_file(t)),
        ("proc/stat", stat_file(t)),
        ("proc/meminfo", meminfo_file(t)),
        ("proc/sys/vm/drop_caches", String::new()),
        ("etc/issue", "Simulated 6.6 \\n \\l\n".to_owned()),
        ("data/file", "data\n".repeat(1000)),
    ]
    .map(|(path, text)| (path.to_owned(), text))
    .into();
    for process in PROCESSES.iter().filter(|one| one.started(t)) {
        let pid = process.pid;
        files.push((format!("proc/{pid}/stat"), process_stat_file(process, t)));
        files.push((format!("proc/{pid}/smaps"), smaps_file(process, t)));
    }
    files
}

/// A list of `top -b`; `%CPU` is the load of each process from `since` to `t`.
pub fn top_list(t: u64, since: u64) -> String {
    let mut text = format!(
        "top - up {} s\n\n    PID USER      PR  NI S  %CPU COMMAND\n",
        t / 100
    );
    for process in PROCESSES.iter().filter(|one| one.started(t)) {
        let used = process.ticks(t) - process.ticks(since);
        let load = used as f64 / (t - since) as f64 * 100.0;
        text.push_str(&format!(
            "{:>7} root      20   0 S {load:>5.1} {}\n",
            process.pid, process.name
        ));
    }
    text
}
