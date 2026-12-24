//! What happens in each example that is recorded from the scripted device.

use jiff::civil::date;

use crate::example_device::{Course, Memory, Story, Task};

/// A program that has run since the device started.
fn program(pid: u64, name: &'static str, threads: u64, cpu: Course, memory: Memory) -> Task {
    Task {
        pid,
        name,
        starts: None,
        ends: None,
        booted: pid / 4,
        nice: 0,
        rt_priority: 0,
        threads,
        console: false,
        cpu,
        memory: Some(memory),
    }
}

fn memory(heap: Course, anonymous: Course, library: u64) -> Memory {
    Memory {
        heap,
        anonymous,
        swapped_heap: &[],
        library,
        frames: 0,
        huge: 0,
    }
}

fn systemd(cpu: Course) -> Task {
    program(
        1,
        "systemd",
        1,
        cpu,
        memory(&[(0, 3100)], &[(0, 900)], 5200),
    )
}

fn journald(cpu: Course) -> Task {
    let heap = &[(0, 2400), (30, 2900), (60, 2600)];
    program(212, "journald", 1, cpu, memory(heap, &[(0, 1800)], 1900))
}

fn netlinkd(cpu: Course) -> Task {
    program(
        418,
        "netlinkd",
        1,
        cpu,
        memory(&[(0, 4200)], &[(0, 2600)], 2800),
    )
}

/// The buffers of the frames are shared with `hmi_shell`.
const FRAMES: u64 = 16_384;

fn media_server(cpu: Course) -> Task {
    let heap = &[
        (0, 61_000),
        (16, 68_000),
        (30, 63_000),
        (44, 71_000),
        (60, 66_000),
    ];
    let memory = Memory {
        frames: FRAMES,
        ..memory(heap, &[(0, 38_000)], 14_000)
    };
    program(533, "media_server", 8, cpu, memory)
}

fn nav_engine(cpu: Course) -> Task {
    let heap = &[(0, 92_000), (24, 98_000), (48, 94_000)];
    let memory = Memory {
        huge: 32_768,
        ..memory(heap, &[(0, 61_440)], 11_000)
    };
    program(561, "nav_engine", 6, cpu, memory)
}

fn hmi_shell(cpu: Course, heap: Course) -> Task {
    let memory = Memory {
        frames: FRAMES,
        ..memory(heap, &[(0, 34_000)], 21_000)
    };
    program(602, "hmi_shell", 12, cpu, memory)
}

/// The real-time task: its memory is locked.
fn sensor_hub(cpu: Course) -> Task {
    let memory = memory(&[(0, 6200)], &[(0, 4096)], 1400);
    Task {
        rt_priority: 50,
        ..program(640, "sensor_hub", 3, cpu, memory)
    }
}

fn ota_agent(cpu: Course) -> Task {
    let memory = Memory {
        swapped_heap: &[(0, 6200)],
        ..memory(&[(0, 9800)], &[(0, 5600)], 6400)
    };
    Task {
        nice: 5,
        ..program(702, "ota_agent", 2, cpu, memory)
    }
}

/// Started by hand on the serial console.
fn diag_service(cpu: Course) -> Task {
    on_console(program(
        755,
        "diag service",
        1,
        cpu,
        memory(&[(0, 3300)], &[(0, 1900)], 2400),
    ))
}

fn on_console(task: Task) -> Task {
    Task {
        console: true,
        ..task
    }
}

fn kworker(cpu: Course) -> Task {
    Task {
        pid: 1042,
        name: "kworker/u8:2",
        starts: None,
        ends: None,
        booted: 4100,
        nice: 0,
        rt_priority: 0,
        threads: 1,
        console: false,
        cpu,
        memory: None,
    }
}

const HMI_HEAP: Course = &[(0, 71_000)];

pub fn short() -> Story {
    Story {
        folder: "short",
        args: &["short"],
        start: date(2026, 12, 22).at(10, 0, 0, 0),
        baseline: "synthetic-1.0",
        uptime: 5000,
        restarts: false,
        tasks: vec![
            systemd(&[(0, 1)]),
            journald(&[(0, 3)]),
            netlinkd(&[(0, 4), (20, 6), (28, 4)]),
            media_server(&[(0, 29), (14, 33), (26, 28), (40, 31)]),
            nav_engine(&[(0, 16), (18, 22), (32, 15)]),
            hmi_shell(&[(0, 9), (10, 14), (22, 8)], HMI_HEAP),
            sensor_hub(&[(0, 7)]),
            ota_agent(&[(0, 2)]),
            diag_service(&[(0, 2)]),
            kworker(&[(0, 2)]),
        ],
        iowait: &[(0, 2)],
        cache: &[(0, 812_000), (40, 814_000)],
        major_faults: 0,
    }
}

/// `hmi_shell` peaks, and in the middle of the peak a program runs for 6 seconds, between two
/// process samples.
pub fn top_compare() -> Story {
    Story {
        folder: "top_compare",
        args: &["top_compare", "-t", "60"],
        start: date(2026, 12, 22).at(10, 30, 0, 0),
        baseline: "synthetic-1.0",
        uptime: 5000,
        restarts: false,
        tasks: vec![
            systemd(&[(0, 1)]),
            journald(&[(0, 3), (32, 6), (44, 3)]),
            netlinkd(&[(0, 4)]),
            media_server(&[(0, 31), (28, 34), (44, 30)]),
            nav_engine(&[(0, 34), (20, 42), (40, 36), (60, 38)]),
            hmi_shell(
                &[
                    (0, 16),
                    (20, 24),
                    (28, 60),
                    (32, 118),
                    (36, 112),
                    (42, 40),
                    (50, 18),
                ],
                &[(0, 71_000), (26, 72_000), (34, 118_000), (48, 86_000)],
            ),
            sensor_hub(&[(0, 7)]),
            ota_agent(&[(0, 2)]),
            diag_service(&[(0, 2)]),
            kworker(&[(0, 2), (32, 7), (40, 2)]),
            Task {
                starts: Some(32),
                ends: Some(38),
                ..program(
                    1380,
                    "thumbnailer",
                    1,
                    &[(32, 108)],
                    memory(&[(32, 14_000), (37, 46_000)], &[(32, 22_000)], 3600),
                )
            },
        ],
        iowait: &[(0, 2), (30, 2), (33, 12), (40, 2)],
        cache: &[(0, 812_000), (30, 814_000), (40, 842_000)],
        major_faults: 0,
    }
}

/// Every read comes from the storage: the device waits for it, the kernel's worker moves the data,
/// and the programs load their pages again after the cache is dropped.
pub fn fsread_stress() -> Story {
    Story {
        folder: "fsread_stress",
        args: &["fsread_stress", "-t", "60", "--file", "/data/video.bin"],
        start: date(2026, 12, 22).at(11, 0, 0, 0),
        baseline: "synthetic-1.0",
        uptime: 5000,
        restarts: false,
        tasks: vec![
            systemd(&[(0, 1)]),
            journald(&[(0, 3)]),
            netlinkd(&[(0, 4)]),
            media_server(&[(0, 30), (30, 34), (60, 30)]),
            nav_engine(&[(0, 18), (24, 23), (48, 17)]),
            hmi_shell(&[(0, 10), (36, 14), (48, 9)], HMI_HEAP),
            sensor_hub(&[(0, 7)]),
            ota_agent(&[(0, 2)]),
            diag_service(&[(0, 2)]),
            kworker(&[(0, 26), (20, 31), (40, 24), (60, 28)]),
        ],
        iowait: &[(0, 85)],
        cache: &[
            (0, 420_000),
            (10, 510_000),
            (20, 450_000),
            (40, 530_000),
            (60, 470_000),
        ],
        major_faults: 3,
    }
}

/// The threads of a program, the same as in the other stories: `wchan` has a value only for one
/// with a single thread.
fn threads(name: &str) -> u64 {
    match name {
        "hmi_shell" => 12,
        "media_server" => 8,
        "nav_engine" => 6,
        "sensor_hub" => 3,
        "ota_agent" => 2,
        _ => 1,
    }
}

/// A program as it runs in `load`: the resident kB of its heap, anonymous memory and file.
fn loaded(
    pid: u64,
    name: &'static str,
    cpu: Course,
    heap: Course,
    anonymous: Course,
    library: u64,
) -> Task {
    program(
        pid,
        name,
        threads(name),
        cpu,
        memory(heap, anonymous, library),
    )
}

/// Swap out a part of the heap, and map the frame buffers.
fn with(task: Task, swapped_heap: Course, frames: u64) -> Task {
    Task {
        memory: task.memory.map(|memory| Memory {
            swapped_heap,
            frames,
            ..memory
        }),
        ..task
    }
}

/// The programs of `load` and `load-after` that the new build does not change.
fn systemd_loaded() -> Task {
    loaded(1, "systemd", &[(0, 1)], &[(0, 3100)], &[(0, 900)], 5200)
}

const JOURNALD_CPU: Course = &[(0, 2), (180, 2), (220, 8), (300, 7), (340, 2), (600, 2)];
const NAV_CPU: Course = &[
    (0, 10),
    (30, 9),
    (220, 10),
    (245, 80),
    (260, 150),
    (300, 160),
    (320, 150),
    (340, 170),
    (370, 162),
    (400, 153),
    (420, 40),
    (440, 10),
    (480, 12),
    (520, 34),
    (545, 9),
    (600, 9),
];
const OTA_CPU: Course = &[
    (0, 0),
    (450, 0),
    (470, 60),
    (490, 74),
    (520, 73),
    (540, 39),
    (560, 2),
    (570, 0),
];
const SENSOR_CPU: Course = &[(0, 8), (30, 5), (60, 8), (100, 6), (600, 7)];

/// A part of both heaps of the leaking programs goes to swap while the device is busy.
const MEDIA_SWAPPED: Course = &[
    (0, 0),
    (230, 0),
    (300, 56_000),
    (396, 128_000),
    (470, 96_000),
    (600, 92_000),
];
const NAV_SWAPPED: Course = &[
    (0, 0),
    (260, 0),
    (396, 54_200),
    (470, 40_000),
    (600, 38_000),
];
const OTA_SWAPPED: Course = &[(0, 4000)];

const LOAD_IOWAIT: Course = &[(0, 3), (240, 3), (260, 13), (390, 13), (410, 3)];
const LOAD_CACHE: Course = &[
    (0, 820_000),
    (200, 940_000),
    (270, 800_000),
    (320, 650_000),
    (390, 700_000),
    (450, 1_080_000),
    (600, 1_190_000),
];

fn ota_loaded(pid: u64) -> Task {
    let task = loaded(pid, "ota_agent", OTA_CPU, &[(0, 8800)], &[(0, 9000)], 7000);
    Task {
        nice: 5,
        ..with(task, OTA_SWAPPED, 0)
    }
}

fn sensor_loaded(pid: u64, heap: Course) -> Task {
    Task {
        rt_priority: 50,
        ..loaded(pid, "sensor_hub", SENSOR_CPU, heap, &[(0, 2600)], 4100)
    }
}

/// Ten minutes of a running device: `media_server` and `nav_engine` leak, and in the middle they are
/// busy, so that the CPU load is high and memory goes to swap.
pub fn load() -> Story {
    let media = loaded(
        533,
        "media_server",
        &[
            (0, 6),
            (60, 6),
            (80, 18),
            (100, 86),
            (120, 109),
            (150, 105),
            (180, 98),
            (240, 110),
            (280, 94),
            (320, 112),
            (360, 112),
            (380, 85),
            (400, 18),
            (420, 6),
            (600, 6),
        ],
        &[(0, 38_000), (600, 98_800)],
        &[(0, 72_000), (600, 98_440)],
        8000,
    );
    let nav = loaded(
        561,
        "nav_engine",
        NAV_CPU,
        &[(0, 96_000), (600, 114_000)],
        &[(0, 54_000), (600, 61_100)],
        31_000,
    );
    let nav = Task {
        memory: nav.memory.map(|memory| Memory {
            huge: 32_768,
            ..memory
        }),
        ..nav
    };
    let hmi = loaded(
        602,
        "hmi_shell",
        &[
            (0, 13),
            (60, 13),
            (80, 26),
            (100, 53),
            (120, 27),
            (140, 13),
            (350, 13),
            (380, 30),
            (400, 60),
            (420, 47),
            (440, 18),
            (600, 12),
        ],
        &[(0, 61_000)],
        &[(0, 40_000)],
        29_616,
    );
    Story {
        folder: "load",
        args: &["base_load", "-t", "600"],
        start: date(2026, 12, 22).at(9, 30, 0, 0),
        baseline: "synthetic-1.0",
        uptime: 5000,
        restarts: false,
        tasks: vec![
            systemd_loaded(),
            loaded(
                212,
                "journald",
                JOURNALD_CPU,
                &[(0, 2400)],
                &[(0, 1100)],
                3000,
            ),
            loaded(
                418,
                "netlinkd",
                &[
                    (0, 2),
                    (370, 2),
                    (390, 6),
                    (420, 18),
                    (460, 19),
                    (500, 6),
                    (540, 2),
                ],
                &[(0, 4200)],
                &[(0, 1800)],
                3900,
            ),
            with(media, MEDIA_SWAPPED, FRAMES),
            with(nav, NAV_SWAPPED, 0),
            with(hmi, &[], FRAMES),
            sensor_loaded(640, &[(0, 5200)]),
            ota_loaded(702),
            on_console(loaded(
                755,
                "diag service",
                &[(0, 1)],
                &[(0, 3400)],
                &[(0, 1500)],
                2800,
            )),
        ],
        iowait: LOAD_IOWAIT,
        cache: LOAD_CACHE,
        major_faults: 0,
    }
}

/// The task of `load` with the ID that the next start of the device gave it, and what the new build
/// changed about it.
fn renumbered(task: Task) -> Task {
    let mut task = task;
    match task.name {
        "journald" => {
            task.pid = 208;
            task.memory = task.memory.map(|memory| Memory {
                heap: &[(0, 4448)],
                ..memory
            });
        }
        "netlinkd" => {
            task.pid = 431;
            task.cpu = &[
                (0, 6),
                (370, 6),
                (390, 10),
                (420, 22),
                (460, 22),
                (500, 10),
                (540, 6),
            ];
        }
        "media_server" => {
            task.pid = 547;
            task.cpu = &[
                (0, 8),
                (60, 9),
                (80, 21),
                (100, 88),
                (120, 112),
                (150, 108),
                (180, 100),
                (240, 112),
                (280, 96),
                (320, 114),
                (360, 114),
                (380, 88),
                (400, 21),
                (420, 9),
                (600, 9),
            ];
            task.memory = task.memory.map(|memory| Memory {
                swapped_heap: &[
                    (0, 0),
                    (230, 0),
                    (300, 60_000),
                    (396, 134_000),
                    (470, 102_000),
                    (600, 98_960),
                ],
                ..memory
            });
        }
        "nav_engine" => {
            task.pid = 574;
            task.memory = task.memory.map(|memory| Memory {
                anonymous: &[(0, 60_100), (600, 67_200)],
                ..memory
            });
        }
        "hmi_shell" => {
            task.pid = 611;
            task.cpu = &[
                (0, 37),
                (60, 37),
                (80, 50),
                (100, 77),
                (120, 51),
                (140, 37),
                (350, 37),
                (380, 54),
                (400, 84),
                (420, 71),
                (440, 42),
                (600, 36),
            ];
            task.memory = task.memory.map(|memory| Memory {
                heap: &[(0, 211_000)],
                anonymous: &[(0, 105_040)],
                ..memory
            });
        }
        "sensor_hub" => {
            task.pid = 655;
            task.memory = task.memory.map(|memory| Memory {
                heap: &[(0, 5200), (600, 41_350)],
                ..memory
            });
        }
        "ota_agent" => task.pid = 719,
        "diag service" => task.pid = 768,
        _ => {}
    }
    task
}

/// `load` a day later with a new build of the device's software: `hmi_shell` needs more, and
/// `sensor_hub` leaks.
pub fn load_after() -> Story {
    let load = load();
    Story {
        folder: "load-after",
        args: &["base_load", "-t", "600", "-n", "BASE_LOAD_NEW_BUILD"],
        start: date(2026, 12, 23).at(9, 30, 0, 0),
        baseline: "synthetic-1.1",
        uptime: 6300,
        tasks: load.tasks.into_iter().map(renumbered).collect(),
        ..load
    }
}

/// A program that starts `at` this second of the startup and reaches its memory 20 seconds later.
/// The courses of its heap and anonymous memory begin at that second.
fn started(
    pid: u64,
    name: &'static str,
    at: u64,
    cpu: Course,
    heap: Course,
    anonymous: Course,
    library: u64,
) -> Task {
    Task {
        starts: Some(at),
        ..loaded(pid, name, cpu, heap, anonymous, library)
    }
}

/// The device starts: the programs come one after the other, each busy at first. Here a second of
/// the story is a second of uptime.
pub fn startup() -> Story {
    let media = started(
        533,
        "media_server",
        21,
        &[
            (21, 130),
            (24, 110),
            (34, 70),
            (44, 40),
            (64, 18),
            (84, 11),
            (104, 8),
            (150, 6),
        ],
        &[(21, 9000), (41, 34_000)],
        &[(21, 14_000), (41, 68_000)],
        8000,
    );
    let hmi = started(
        602,
        "hmi_shell",
        16,
        &[
            (16, 160),
            (24, 120),
            (34, 60),
            (44, 35),
            (64, 17),
            (84, 11),
            (150, 10),
        ],
        &[(16, 14_000), (36, 58_000)],
        &[(16, 9000), (36, 38_000)],
        27_616,
    );
    let nav = started(
        561,
        "nav_engine",
        34,
        &[
            (34, 180),
            (44, 150),
            (54, 105),
            (64, 70),
            (84, 40),
            (104, 24),
            (124, 16),
            (150, 13),
        ],
        &[(34, 22_000), (54, 90_000)],
        &[(34, 12_000), (54, 50_000)],
        31_000,
    );
    Story {
        folder: "startup",
        args: &["startup", "-t", "136"],
        start: date(2026, 12, 22).at(9, 30, 0, 0),
        baseline: "synthetic-1.0",
        uptime: 0,
        restarts: true,
        tasks: vec![
            started(
                1,
                "systemd",
                1,
                &[(1, 75), (14, 30), (24, 10), (44, 3), (64, 1)],
                &[(1, 1200), (21, 3100)],
                &[(1, 400), (21, 900)],
                5200,
            ),
            started(
                212,
                "journald",
                3,
                &[(3, 45), (14, 22), (24, 10), (44, 4), (64, 2)],
                &[(3, 800), (23, 2400)],
                &[(3, 400), (23, 1100)],
                3000,
            ),
            started(
                245,
                "udevd",
                3,
                &[(3, 75), (14, 24), (24, 6), (44, 1)],
                &[(3, 900), (23, 2000)],
                &[(3, 300), (23, 1000)],
                2100,
            ),
            started(
                418,
                "netlinkd",
                9,
                &[(9, 55), (14, 35), (24, 18), (44, 7), (64, 3), (84, 2)],
                &[(9, 1500), (29, 4200)],
                &[(9, 700), (29, 1800)],
                3900,
            ),
            with(media, &[], FRAMES),
            with(hmi, &[], FRAMES),
            nav,
            Task {
                rt_priority: 50,
                ..started(
                    640,
                    "sensor_hub",
                    11,
                    &[(11, 40), (24, 20), (44, 10), (64, 7)],
                    &[(11, 2000), (31, 5200)],
                    &[(11, 900), (31, 2600)],
                    4100,
                )
            },
            Task {
                nice: 5,
                ..started(
                    702,
                    "ota_agent",
                    72,
                    &[(72, 100), (84, 45), (104, 14), (124, 7), (150, 4)],
                    &[(72, 2500), (92, 8800)],
                    &[(72, 2500), (92, 9000)],
                    7000,
                )
            },
            on_console(started(
                755,
                "diag service",
                48,
                &[(48, 30), (64, 4), (84, 1)],
                &[(48, 1200), (68, 3400)],
                &[(48, 500), (68, 1500)],
                2800,
            )),
        ],
        iowait: &[(0, 40), (30, 30), (60, 8), (90, 3)],
        cache: &[
            (0, 300_000),
            (24, 450_000),
            (44, 665_000),
            (64, 750_000),
            (84, 800_000),
            (104, 838_000),
            (150, 865_000),
        ],
        major_faults: 0,
    }
}

pub fn stories() -> [Story; 6] {
    [
        short(),
        top_compare(),
        fsread_stress(),
        load(),
        load_after(),
        startup(),
    ]
}
