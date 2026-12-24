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

fn diag_service(cpu: Course) -> Task {
    program(
        755,
        "diag service",
        1,
        cpu,
        memory(&[(0, 3300)], &[(0, 1900)], 2400),
    )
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

pub fn stories() -> [Story; 3] {
    [short(), top_compare(), fsread_stress()]
}
