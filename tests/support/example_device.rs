//! The scripted device the examples are recorded from: what runs on it is a [`Story`], data only,
//! and its answers are pure functions of the story and the time on a fake clock. Integers only, so
//! that every machine gives the same bytes.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use sysperf_recorder::{Clock, ConnectionError, DeviceConnection};

use crate::support::{FakeClock, UPTIME_COMMAND};

/// Points of (second of the story, value), linear between them, constant before the first and
/// after the last.
pub type Course = &'static [(u64, u64)];

pub struct Story {
    /// The folder in `examples/`.
    pub folder: &'static str,
    /// What follows `test` on the command line.
    pub args: &'static [&'static str],
    pub start: jiff::civil::DateTime,
    pub baseline: &'static str,
    /// The uptime in seconds at second 0 of the story.
    pub uptime: u64,
    /// The recording restarts the device first; the story begins with that restart.
    pub restarts: bool,
    pub tasks: Vec<Task>,
    /// The disk wait in percent of one core.
    pub iowait: Course,
    /// The page cache in kB, shared memory included.
    pub cache: Course,
    /// Major page faults of each program per second.
    pub major_faults: u64,
}

pub struct Task {
    pub pid: u64,
    pub name: &'static str,
    /// The second of the story it starts at; `None`: it has run since the device started.
    pub starts: Option<u64>,
    pub ends: Option<u64>,
    /// Seconds of uptime at which a task without `starts` was started.
    pub booted: u64,
    pub nice: i64,
    /// 0: no real-time task. A real-time task locks its memory.
    pub rt_priority: u64,
    pub threads: u64,
    /// Whether it was started on the serial console.
    pub console: bool,
    /// Percent of one core.
    pub cpu: Course,
    /// `None`: a kernel thread.
    pub memory: Option<Memory>,
}

/// In kB.
pub struct Memory {
    pub heap: Course,
    pub anonymous: Course,
    pub swapped_heap: Course,
    /// The resident size of the program's own file.
    pub library: u64,
    /// The resident size of the shared frame buffers it maps.
    pub frames: u64,
    /// The part of the anonymous memory in huge pages.
    pub huge: u64,
}

const CORES: u64 = 4;
/// `/proc/meminfo` `MemTotal`: 3840 MB.
const MEM_TOTAL: u64 = 3840 * 1024;
const SWAP_TOTAL: u64 = 1_048_572;
/// The resident kB of the C library that each program maps.
const LIBC: u64 = 1700;
const STACK: u64 = 132;
/// Time of `top -b -n 2 -d 3`, where 3.1 s covers both lists, and of a read of the file.
const TOP_TIME: Duration = Duration::from_millis(3100);
const READ_TIME: Duration = Duration::from_secs(2);
/// What the device used before the recording: ticks of disk wait, and interrupts per second. A
/// device that restarts has used nothing yet.
const IOWAIT_BEFORE: u64 = 18_000;
const IRQ: u64 = 1;
const SOFTIRQ: u64 = 4;
/// The uptime of a device before the recording restarts it, and how long it is away.
const UPTIME_BEFORE_RESTART: &str = "5000.00 16800.00\n";
const BOOT_TIME: Duration = Duration::from_secs(12);
/// `ttyS0`: major 4, minor 64.
const SERIAL_CONSOLE: u64 = 4 * 256 + 64;
/// The signals that the first process blocks while it waits for them.
const BLOCKED_BY_INIT: u64 = 671_173_123;

fn value(course: Course, second: u64) -> u64 {
    let Some(&(first, mut before)) = course.first() else {
        return 0;
    };
    let mut from = first;
    for &(to, after) in course {
        if second <= to {
            if second <= from {
                return after;
            }
            let passed = (second - from) as i64;
            let change = (after as i64 - before as i64) * passed / (to - from) as i64;
            return (before as i64 + change) as u64;
        }
        (from, before) = (to, after);
    }
    before
}

/// A fixed hash, so that lines look alive and are the same in every run.
fn noise(pid: u64, block: u64) -> u64 {
    let mixed = pid.wrapping_mul(2_654_435_761) ^ block.wrapping_mul(40_503).wrapping_add(12_345);
    mixed.wrapping_mul(2_246_822_519) >> 13
}

/// `kb` as whole pages of 4 kB.
fn pages(kb: u64) -> u64 {
    kb / 4 * 4
}

impl Task {
    fn alive(&self, t: u64) -> bool {
        self.starts.is_none_or(|start| t >= start * 100)
            && self.ends.is_none_or(|end| t < end * 100)
    }

    /// The ticks used in second `s` of the story.
    fn used_in(&self, s: u64) -> u64 {
        if !self.alive(s * 100) {
            return 0;
        }
        value(self.cpu, s) * (85 + noise(self.pid, s / 4) % 31) / 100
    }

    /// The CPU time used by the whole second `n`, in ticks.
    fn used_by(&self, story: &Story, n: u64) -> u64 {
        let before = match self.starts {
            None => value(self.cpu, 0) * (story.uptime - self.booted),
            Some(_) => 0,
        };
        before + (0..n).map(|s| self.used_in(s)).sum::<u64>()
    }

    /// The CPU time used by `t`, in hundredths of a second since the story began.
    fn ticks(&self, story: &Story, t: u64) -> u64 {
        self.used_by(story, t / 100) + self.used_in(t / 100) * (t % 100) / 100
    }

    /// The start time, in ticks since the device started.
    fn start_time(&self, story: &Story) -> u64 {
        self.starts
            .map_or(self.booted, |start| story.uptime + start)
            * 100
    }

    fn mappings(&self, t: u64) -> Vec<Mapping> {
        let Some(memory) = &self.memory else {
            return Vec::new();
        };
        let second = t / 100;
        let heap = pages(value(memory.heap, second));
        let swapped = pages(value(memory.swapped_heap, second));
        let anonymous = pages(value(memory.anonymous, second));
        let start = 0x55d0_0000_0000_u64 + (self.pid << 24);
        let program = format!("/usr/bin/{}", self.name.replace(' ', "-"));
        let mut mappings = vec![
            Mapping {
                shared_clean: pages(memory.library / 4),
                private_clean: pages(memory.library - memory.library / 4),
                ..Mapping::new(start, "r-xp", &program, memory.library + 512)
            },
            Mapping {
                private_dirty: heap,
                swap: swapped,
                lazy_free: if heap > 16_000 { pages(heap / 64) } else { 0 },
                ..Mapping::new(start + 0x80_0000, "rw-p", "[heap]", heap + swapped + 264)
            },
            Mapping {
                private_dirty: anonymous,
                huge: memory.huge,
                ..Mapping::new(0x7f10_0000_0000, "rw-p", "", anonymous + 512)
            },
        ];
        if memory.frames > 0 {
            mappings.push(Mapping {
                shared_dirty: memory.frames,
                ..Mapping::new(0x7f20_0000_0000, "rw-s", "/dev/shm/frames", memory.frames)
            });
        }
        mappings.push(Mapping {
            shared_clean: LIBC - 120,
            private_dirty: 120,
            ..Mapping::new(0x7f30_0000_0000, "r-xp", "/usr/lib/libc.so.6", 2212)
        });
        mappings.push(Mapping {
            private_dirty: STACK,
            ..Mapping::new(0x7ffd_0000_0000, "rw-p", "[stack]", STACK + 4)
        });
        if self.rt_priority > 0 {
            for mapping in &mut mappings {
                mapping.locked = mapping.rss();
            }
        }
        mappings
    }
}

#[derive(Default)]
struct Mapping {
    start: u64,
    rights: &'static str,
    path: String,
    size: u64,
    shared_clean: u64,
    shared_dirty: u64,
    private_clean: u64,
    private_dirty: u64,
    lazy_free: u64,
    huge: u64,
    swap: u64,
    locked: u64,
}

impl Mapping {
    fn new(start: u64, rights: &'static str, path: &str, size: u64) -> Self {
        Self {
            start,
            rights,
            path: path.to_owned(),
            size: pages(size),
            ..Self::default()
        }
    }

    fn rss(&self) -> u64 {
        self.shared_clean + self.shared_dirty + self.private_clean + self.private_dirty
    }

    /// The part written by the program, not backed by a file.
    fn anonymous(&self) -> u64 {
        if self.path.starts_with('/') {
            0
        } else {
            self.private_dirty
        }
    }

    fn text(&self) -> String {
        let rss = self.rss();
        let shared = self.shared_clean + self.shared_dirty;
        let dirty = self.shared_dirty / 2 + self.private_dirty;
        let values = [
            ("Size", self.size),
            ("KernelPageSize", 4),
            ("MMUPageSize", 4),
            ("Rss", rss),
            ("Pss", rss - shared / 2),
            ("Pss_Dirty", dirty),
            ("Shared_Clean", self.shared_clean),
            ("Shared_Dirty", self.shared_dirty),
            ("Private_Clean", self.private_clean),
            ("Private_Dirty", self.private_dirty),
            ("Referenced", pages(rss - rss / 16)),
            ("Anonymous", self.anonymous()),
            ("KSM", 0),
            ("LazyFree", self.lazy_free),
            ("AnonHugePages", self.huge),
            ("ShmemPmdMapped", 0),
            ("FilePmdMapped", 0),
            ("Shared_Hugetlb", 0),
            ("Private_Hugetlb", 0),
            ("Swap", self.swap),
            ("SwapPss", self.swap),
            ("Locked", self.locked),
        ];
        let lines: String = values
            .iter()
            .map(|(name, value)| format!("{:<16}{value:>8} kB\n", format!("{name}:")))
            .collect();
        let (from, to) = (self.start, self.start + self.size * 1024);
        format!(
            "{from:012x}-{to:012x} {} 00000000 00:00 0 {:>20}\n{lines}THPeligible:    {}\n\
             VmFlags: rd mr mw me\n",
            self.rights,
            self.path,
            u8::from(self.huge > 0)
        )
    }
}

/// The counters of a `cpu` line that are not 0, in ticks.
#[derive(Clone, Copy)]
struct Counters {
    user: u64,
    nice: u64,
    system: u64,
    idle: u64,
    iowait: u64,
    irq: u64,
    softirq: u64,
}

impl Counters {
    fn all(self) -> [u64; 7] {
        [
            self.user,
            self.nice,
            self.system,
            self.idle,
            self.iowait,
            self.irq,
            self.softirq,
        ]
    }

    fn busy(self) -> u64 {
        self.all().iter().sum::<u64>() - self.idle
    }

    /// At the whole second `n` of the story.
    fn at_second(story: &Story, n: u64) -> Self {
        let uptime = story.uptime + n;
        let mut counters = Self {
            user: 0,
            nice: 0,
            system: 0,
            idle: 0,
            iowait: IOWAIT_BEFORE * u64::from(!story.restarts)
                + (0..n).map(|s| value(story.iowait, s)).sum::<u64>(),
            irq: IRQ * uptime,
            softirq: SOFTIRQ * uptime,
        };
        for task in &story.tasks {
            let ticks = task.used_by(story, n);
            counters.system += ticks / 4;
            if task.nice > 0 {
                counters.nice += ticks - ticks / 4;
            } else {
                counters.user += ticks - ticks / 4;
            }
        }
        counters.idle = CORES * 100 * uptime - counters.busy();
        counters
    }

    /// At `t`, linear within a second.
    ///
    /// # Panics
    ///
    /// When the story asks for more than the cores can give.
    fn at(story: &Story, t: u64) -> Self {
        let from = Self::at_second(story, t / 100);
        let to = Self::at_second(story, t / 100 + 1);
        assert!(
            to.busy() - from.busy() <= CORES * 100,
            "{}: more load than {CORES} cores in second {}",
            story.folder,
            t / 100
        );
        let [a, b] = [from.all(), to.all()];
        let [user, nice, system, idle, iowait, irq, softirq] =
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * (t % 100) / 100);
        Self {
            user,
            nice,
            system,
            idle,
            iowait,
            irq,
            softirq,
        }
    }
}

#[derive(Clone)]
pub struct ExampleDevice {
    story: Rc<Story>,
    clock: FakeClock,
    /// The time on the clock at which the device was restarted.
    rebooted: Rc<Cell<Option<Duration>>>,
}

impl ExampleDevice {
    pub fn new(story: Story, clock: &FakeClock) -> Self {
        Self {
            story: Rc::new(story),
            clock: clock.clone(),
            rebooted: Rc::default(),
        }
    }

    /// Hundredths of a second since the story began.
    fn now(&self) -> u64 {
        let boot = self.rebooted.get().unwrap_or_default();
        (self.clock.elapsed().saturating_sub(boot).as_millis() / 10) as u64
    }

    /// The tasks there are at `t`, in the order of the shell pattern `/proc/[0-9]*`.
    fn tasks(&self, t: u64) -> Vec<&Task> {
        let mut tasks: Vec<&Task> = self
            .story
            .tasks
            .iter()
            .filter(|task| task.alive(t))
            .collect();
        tasks.sort_by_key(|task| task.pid.to_string());
        tasks
    }

    fn uptime_file(&self, t: u64) -> String {
        let uptime = self.story.uptime * 100 + t;
        let idle = Counters::at(&self.story, t).idle;
        format!(
            "{}.{:02} {}.{:02}\n",
            uptime / 100,
            uptime % 100,
            idle / 100,
            idle % 100
        )
    }

    fn cpu_lines(&self, t: u64) -> String {
        let counters = Counters::at(&self.story, t).all();
        let line = |name: &str, values: [u64; 7]| {
            let values = values.map(|value| value.to_string()).join(" ");
            format!("{name} {values} 0 0 0\n")
        };
        let mut text = line("cpu ", counters);
        for core in 0..CORES {
            let share = counters.map(|all| all / CORES + u64::from(core < all % CORES));
            text.push_str(&line(&format!("cpu{core}"), share));
        }
        text
    }

    fn meminfo(&self, t: u64) -> String {
        let tasks = self.tasks(t);
        let mappings: Vec<Mapping> = tasks.iter().flat_map(|task| task.mappings(t)).collect();
        let sum = |value: fn(&Mapping) -> u64| mappings.iter().map(value).sum::<u64>();
        let frames = tasks
            .iter()
            .filter_map(|task| task.memory.as_ref().map(|memory| memory.frames))
            .max()
            .unwrap_or(0);
        let programs: u64 = tasks
            .iter()
            .filter_map(|task| task.memory.as_ref().map(|memory| memory.library))
            .sum();
        let anonymous = sum(Mapping::anonymous);
        let locked = sum(|mapping| mapping.locked);
        let swapped = sum(|mapping| mapping.swap);
        let threads: u64 = tasks.iter().map(|task| task.threads).sum();
        let shmem = frames + 2048;
        let cached = pages(value(self.story.cache, t / 100));
        let file = cached - shmem;
        let buffers = 42_000 + pages(t / 100 * 40);
        let (reclaimable, unreclaimable) = (52_000, 32_400);
        let slab = reclaimable + unreclaimable;
        let kernel_stack = threads * 16 + 1200;
        let page_tables = sum(|mapping| mapping.size) / 400 / 4 * 4 + 1200;
        let (percpu, vmalloc) = (1856, 24_576);
        // Read now and then by the programs, so that the lines are not flat.
        let jitter = noise(7, t / 400) % 500 * 4;
        let free = MEM_TOTAL
            - 96_000
            - anonymous
            - cached
            - buffers
            - slab
            - kernel_stack
            - page_tables
            - percpu
            - vmalloc
            - jitter;
        let active_anon = pages(anonymous * 3 / 4);
        let inactive_anon = anonymous - active_anon + shmem;
        let active_file = pages(file * 2 / 5);
        let inactive_file = file - active_file + buffers;
        let fields = [
            ("MemTotal", MEM_TOTAL),
            ("MemFree", free),
            ("MemAvailable", free + file * 9 / 10 + buffers + reclaimable),
            ("Buffers", buffers),
            ("Cached", cached),
            ("SwapCached", swapped / 64 * 4),
            ("Active", active_anon + active_file),
            ("Inactive", inactive_anon + inactive_file),
            ("Active(anon)", active_anon),
            ("Inactive(anon)", inactive_anon),
            ("Active(file)", active_file),
            ("Inactive(file)", inactive_file),
            ("Unevictable", locked),
            ("Mlocked", locked),
            ("SwapTotal", SWAP_TOTAL),
            ("SwapFree", SWAP_TOTAL - swapped),
            ("Zswap", 0),
            ("Zswapped", 0),
            ("Dirty", 16 + noise(11, t / 400) % 60 * 4),
            ("Writeback", noise(13, t / 400) % 4 * 4),
            ("AnonPages", anonymous),
            ("Mapped", programs + LIBC + frames),
            ("Shmem", shmem),
            ("KReclaimable", reclaimable),
            ("Slab", slab),
            ("SReclaimable", reclaimable),
            ("SUnreclaim", unreclaimable),
            ("KernelStack", kernel_stack),
            ("PageTables", page_tables),
            ("SecPageTables", 0),
            ("NFS_Unstable", 0),
            ("Bounce", 0),
            ("WritebackTmp", 0),
            ("CommitLimit", SWAP_TOTAL + MEM_TOTAL / 2),
            ("Committed_AS", anonymous * 2 + shmem),
            ("VmallocTotal", 259_653_632),
            ("VmallocUsed", vmalloc),
            ("VmallocChunk", 0),
            ("Percpu", percpu),
            ("HardwareCorrupted", 0),
            ("AnonHugePages", sum(|mapping| mapping.huge)),
            ("ShmemHugePages", 0),
            ("ShmemPmdMapped", 0),
            ("FileHugePages", 0),
            ("FilePmdMapped", 0),
            ("Hugepagesize", 2048),
            ("Hugetlb", 0),
        ];
        fields
            .iter()
            .map(|(name, value)| format!("{:<16}{value:>9} kB\n", format!("{name}:")))
            .collect()
    }

    /// `/proc/<pid>/stat` with its 52 fields.
    fn stat_line(&self, task: &Task, t: u64) -> String {
        let story = &self.story;
        let mappings = task.mappings(t);
        let kernel = task.memory.is_none();
        let ticks = task.ticks(story, t);
        let used = task.used_in(t / 100);
        let state = match used {
            0 if kernel => "I",
            50.. => "R",
            _ => "S",
        };
        let age = (story.uptime + t / 100) - task.start_time(story) / 100;
        let majflt = if kernel {
            0
        } else {
            40 + task.pid % 30 + story.major_faults * (t / 100).min(age)
        };
        let minflt = if kernel {
            0
        } else {
            900 + task.pid + ticks * 3
        };
        // Only the first process has waited for children that used time.
        let children = u64::from(task.pid == 1);
        let start = 0x55d0_0000_0000_u64 + (task.pid << 24);
        let stack = 0x7ffd_0002_0000_u64;
        let user = |value: u64| if kernel { 0 } else { value };
        let number = |value: u64| value.to_string();
        let library = task.memory.as_ref().map_or(0, |memory| memory.library);
        let parent = match (kernel, task.pid) {
            (true, _) => 2,
            (false, 1) => 0,
            (false, _) => 1,
        };
        let priority = if task.rt_priority > 0 {
            -1 - task.rt_priority as i64
        } else {
            20 + task.nice
        };
        let group = user(task.pid);
        let flags = match (kernel, task.pid) {
            (true, _) => 69_238_880,
            (false, 1) => 4_194_560,
            (false, _) => 4_194_304,
        };
        let fields = [
            state.to_owned(),
            number(parent),
            number(group),
            number(group),
            number(if task.console { SERIAL_CONSOLE } else { 0 }),
            if task.console {
                number(group)
            } else {
                "-1".to_owned()
            },
            number(flags),
            number(minflt),
            number(children * 184_220),
            number(majflt),
            number(children * 912),
            number(ticks - ticks / 4),
            number(ticks / 4),
            number(children * 4210),
            number(children * 1870),
            priority.to_string(),
            task.nice.to_string(),
            number(task.threads),
            "0".to_owned(),
            number(task.start_time(story)),
            number(mappings.iter().map(|mapping| mapping.size).sum::<u64>() * 1024),
            number(mappings.iter().map(Mapping::rss).sum::<u64>() / 4),
            number(u64::MAX),
            number(user(start)),
            number(user(start + library * 1024)),
            number(user(stack)),
            // kstkesp, kstkeip and signal
            "0".to_owned(),
            "0".to_owned(),
            "0".to_owned(),
            number(if task.pid == 1 { BLOCKED_BY_INIT } else { 0 }),
            number(if kernel { 2_147_483_647 } else { 4096 }),
            number(user(17_663)),
            number(u64::from(state != "R" && task.threads == 1)),
            "0".to_owned(),
            "0".to_owned(),
            "17".to_owned(),
            number(noise(task.pid, t / 400) % CORES),
            number(task.rt_priority),
            // `SCHED_FIFO`
            number(u64::from(task.rt_priority > 0)),
            // Delay accounting is off, and there is no virtual machine.
            "0".to_owned(),
            "0".to_owned(),
            "0".to_owned(),
            number(user(start + 0x60_0000)),
            number(user(start + 0x70_0000)),
            number(user(start + 0x80_0000)),
            number(user(stack + 0x100)),
            number(user(stack + 0x140)),
            number(user(stack + 0x140)),
            number(user(stack + 0x400)),
            "0".to_owned(),
        ];
        format!("{} ({}) {}\n", task.pid, task.name, fields.join(" "))
    }

    fn smaps(&self, command: &str, t: u64) -> String {
        let pids = command.strip_prefix("for pid in ").expect("process IDs");
        let pids = pids.split(';').next().expect("process IDs");
        pids.split_whitespace()
            .map(|pid| {
                let pid: u64 = pid.parse().expect("a process ID");
                let task = self.tasks(t).into_iter().find(|task| task.pid == pid);
                let text: String = task.map_or_else(
                    || "=== ended\n".to_owned(),
                    |task| task.mappings(t).iter().map(Mapping::text).collect(),
                );
                format!("=== {pid}\n{text}")
            })
            .collect()
    }

    /// The two lists of `top -b -n 2 -d 3` as procps prints them: the first with the mean since
    /// the start of each process, the second with that of the 3 seconds after the first.
    fn top(&self, t: u64) -> String {
        let first = self.top_list(t, None);
        first + "\n" + &self.top_list(t + 300, Some(t))
    }

    fn top_list(&self, t: u64, since: Option<u64>) -> String {
        let story = &self.story;
        let tasks = self.tasks(t);
        // Load in tenths of a percent of one core.
        let load = |task: &Task| match since {
            Some(since) => (task.ticks(story, t) - task.ticks(story, since)) * 1000 / (t - since),
            None => {
                let age = story.uptime * 100 + t - task.start_time(story);
                task.ticks(story, t)
                    .saturating_mul(1000)
                    .checked_div(age)
                    .unwrap_or(0)
            }
        };
        let now = Counters::at(story, t).all();
        let before = since.map_or([0; 7], |since| Counters::at(story, since).all());
        let passed: [u64; 7] = std::array::from_fn(|i| now[i] - before[i]);
        let all: u64 = passed.iter().sum();
        let [us, ni, sy, id, wa, hi, si] = passed.map(|ticks| tenths(ticks * 1000 / all));
        let time = self
            .clock
            .now()
            .checked_add(jiff::SignedDuration::from_millis(
                (t - self.now()) as i64 * 10,
            ))
            .expect("date in range");
        let memory = self.meminfo(t);
        let field = |name: &str| {
            let line = memory
                .lines()
                .find(|line| line.starts_with(name))
                .expect("a field");
            let kb = line.split_whitespace().nth(1).expect("a value");
            kb.parse::<u64>().expect("a number")
        };
        let mib = |kb: u64| tenths(kb * 10 / 1024);
        let (total, free) = (field("MemTotal:"), field("MemFree:"));
        let buffered = field("Buffers:") + field("Cached:") + field("SReclaimable:");
        let available = field("MemAvailable:");
        let (swap_total, swap_free) = (field("SwapTotal:"), field("SwapFree:"));
        let running = tasks
            .iter()
            .filter(|task| task.used_in(t / 100) >= 50)
            .count();
        let uptime = story.uptime + t / 100;
        let mut text = format!(
            "top - {} up {:>2}:{:02},  1 user,  load average: 1.12, 0.94, 0.81\n\
             Tasks: {:>3} total, {running:>3} running, {:>3} sleeping,   0 stopped,   0 zombie\n\
             %Cpu(s): {us:>4} us, {sy:>4} sy, {ni:>4} ni, {id:>4} id, {wa:>4} wa, {hi:>4} hi, \
             {si:>4} si,  0.0 st\n\
             MiB Mem : {:>8} total, {:>8} free, {:>8} used, {:>8} buff/cache\n\
             MiB Swap: {:>8} total, {:>8} free, {:>8} used. {:>8} avail Mem\n\n\
             {:>7} USER      PR  NI    VIRT    RES    SHR S  %CPU  %MEM     TIME+ COMMAND\n",
            time.strftime("%H:%M:%S"),
            uptime / 3600,
            uptime / 60 % 60,
            tasks.len(),
            tasks.len() - running,
            mib(total),
            mib(free),
            mib(total - free - buffered),
            mib(buffered),
            mib(swap_total),
            mib(swap_free),
            mib(swap_total - swap_free),
            mib(available),
            "PID",
        );
        let mut rows: Vec<(u64, &Task)> = tasks.iter().map(|task| (load(task), *task)).collect();
        rows.sort_by_key(|&(load, task)| (std::cmp::Reverse(load), task.pid));
        for (load, task) in rows {
            let mappings = task.mappings(t);
            let virt: u64 = mappings.iter().map(|mapping| mapping.size).sum();
            let res: u64 = mappings.iter().map(Mapping::rss).sum();
            let shared: u64 = mappings
                .iter()
                .map(|mapping| mapping.shared_clean + mapping.shared_dirty)
                .sum();
            let ticks = task.ticks(story, t);
            let priority = if task.rt_priority > 0 {
                (-1 - task.rt_priority as i64).to_string()
            } else {
                (20 + task.nice).to_string()
            };
            text.push_str(&format!(
                "{:>7} root      {priority:>2} {:>3} {virt:>7} {res:>6} {shared:>6} {} {:>5} {:>5} \
                 {:>9} {}\n",
                task.pid,
                task.nice,
                if task.used_in(t / 100) >= 50 {
                    "R"
                } else {
                    "S"
                },
                tenths(load),
                tenths(res * 1000 / MEM_TOTAL),
                format!(
                    "{}:{:02}.{:02}",
                    ticks / 6000,
                    ticks / 100 % 60,
                    ticks % 100
                ),
                task.name,
            ));
        }
        text
    }
}

/// Tenths with one decimal.
fn tenths(value: u64) -> String {
    format!("{}.{}", value / 10, value % 10)
}

impl DeviceConnection for ExampleDevice {
    /// # Panics
    ///
    /// For a command the program is not known to run.
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
        let t = self.now();
        let head = || self.uptime_file(t) + &self.cpu_lines(t);
        let waits_for_restart = self.story.restarts && self.rebooted.get().is_none();
        let answer = if command == "reboot" {
            self.rebooted.set(Some(self.clock.elapsed()));
            self.clock.advance(BOOT_TIME);
            String::new()
        } else if waits_for_restart && command == UPTIME_COMMAND {
            UPTIME_BEFORE_RESTART.to_owned()
        } else if command.starts_with("for pid in ") && command.contains("/smaps") {
            self.smaps(command, t)
        } else if command == UPTIME_COMMAND {
            self.uptime_file(t)
        } else if command.contains("/etc/issue") {
            format!("{} \\n \\l\n\n", self.story.baseline)
        } else if command.contains("=== processes") {
            let lines: String = self
                .tasks(t)
                .iter()
                .map(|task| self.stat_line(task, t))
                .collect();
            head() + "=== processes\n" + &lines
        } else if command.contains("/proc/meminfo") {
            head() + &self.meminfo(t)
        } else if command.starts_with("top -b") {
            let lists = self.top(t);
            self.clock.advance(TOP_TIME);
            lists
        } else if command.contains("drop_caches") {
            self.clock.advance(READ_TIME);
            String::new()
        } else {
            panic!("unknown device command: {command}")
        };
        Ok(answer)
    }
}
