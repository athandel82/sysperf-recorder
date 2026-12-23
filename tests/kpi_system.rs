//! Every KPI file of the recordings of two made-up devices, with different kernels and numbers of
//! cores, compared line by line with values calculated by hand. It carries no requirement link.

use std::path::Path;

use tempfile::TempDir;

mod support;

use support::kpi::{Listed, Mapping, record_scenario, rows_of, smaps, stat_lines, summary};

const LIBC: &str = "/usr/lib/libc.so.6";

/// The KPI files in the order in which they are printed.
const FILES: [&str; 10] = [
    "KPI_CpuLoad.txt",
    "KPI_MemoryUsage.txt",
    "KPI_ProcTop.txt",
    "KPI_StartupTop_60.txt",
    "KPI_StartupTop_120.txt",
    "KPI_MemoryTop_HeapTotal.txt",
    "KPI_MemoryTop_HeapDelta.txt",
    "KPI_MemoryTop_AnonTotal.txt",
    "KPI_MemoryTop_AnonDelta.txt",
    "KPI_MemoryTop_Total.txt",
];

/// The `cpu` line of the device and one `cpu<N>` line per core.
fn cpu_lines(line: &str, cores: usize) -> String {
    let each: String = (0..cores).map(|n| format!("cpu{n} 1 2 3 4\n")).collect();
    format!("cpu  {line}\n{each}")
}

/// One answer of the sample command: `/proc/uptime`, the `cpu` lines and `/proc/meminfo`.
fn cpu_sample(uptime: &str, line: &str, cores: usize, meminfo: &[(&str, u64)]) -> String {
    let memory: String = meminfo
        .iter()
        .map(|(field, value)| format!("{field}: {value:>10} kB\n"))
        .collect();
    format!("{uptime}\n{}{memory}", cpu_lines(line, cores))
}

fn process_sample(uptime: &str, cores: usize, listed: &[Listed]) -> String {
    format!(
        "{uptime} 1.00\n{}=== processes\n{}",
        cpu_lines("1 2 3 4", cores),
        stat_lines(listed)
    )
}

/// Summarises the recording and compares the printed list and every line of every KPI file.
fn check(directory: &Path, expected: [&[&str]; 10]) {
    let (code, out, err) = summary(directory);

    assert_eq!((code, err.as_str()), (0, ""));
    let paths: String = FILES
        .map(|name| format!("{}\n", directory.join(name).display()))
        .concat();
    assert_eq!(out, paths);
    for (file, lines) in FILES.into_iter().zip(expected) {
        assert_eq!(rows_of(directory, file), lines, "{file}");
    }
}

const CPU_HEADER: &str = "marker CpuLoad.mean CpuLoad2.mean CpuLoad.min CpuLoad.max CpuLoad.len";
const MEMORY_HEADER: &str = "marker MemUsed.mean(%) MemReallyUsed.mean(%) MemUsed.mean(MB) \
                             MemReallyUsed.mean(MB) MemTotal(MB) count";
const TOP_HEADER: &str =
    "PID Command CPU_% TotalTime_Delta UserTime_Delta SystemTime_Delta Samples";
const STARTUP_HEADER: &str =
    "PID Command Age_Seconds StartTime_Ticks CPU_% TotalTime_Ticks Uptime_Seconds";
const HEAP_TOTAL: &str = "ProcId ProcName HeapTotal_Start HeapTotal_End HeapTotal_Delta";
const HEAP_DELTA: &str = "ProcId ProcName HeapDelta_Start HeapDelta_End HeapDelta_Delta";
const ANON_TOTAL: &str = "ProcId ProcName AnonTotal_Start AnonTotal_End AnonTotal_Delta";
const ANON_DELTA: &str = "ProcId ProcName AnonDelta_Start AnonDelta_End AnonDelta_Delta";
const TOTAL: &str = "ProcId ProcName MemTotal_Start MemTotal_End MemTotal_Delta";

/// A new kernel with 4 cores, recorded while it starts.
///
/// | Interval | Seconds | Idle of 4 cores | Load | Busy ticks | All ticks |
/// |---|---|---|---|---|---|
/// | 1 | 4 | 12 of 16 s | 25 % | 400 | 1600 |
/// | 2 | 8.5 | 17 of 34 s | 50 % | 1700 | 3400 |
/// | 3 | 4 | 16 of 16 s | 0 % | 16 | 1600 |
///
/// CPU load: (25 * 4 + 50 * 8.5 + 0 * 4) / 16.5; counter load: 2116 / 6600.
///
/// | ID, start | Name | 20.00 | 60.00 | 100.00 |
/// |---|---|---|---|---|
/// | 120, 400 | Web Content | 800/200 | 6000/3000 | 12000/5000 |
/// | 1, 5 | init | 300/100 | 360/140 | 400/180 |
/// | 130, 1000 | boot.sh | 90/30 | | |
/// | 140, 5000 | late | | 10/0 | 40/10 |
#[test]
fn a_new_kernel_with_four_cores_at_its_startup() {
    let meminfo = |free, available| {
        [
            ("MemTotal", 8_192_000),
            ("MemFree", free),
            ("MemAvailable", available),
            ("Buffers", 102_400),
            ("Cached", 1_024_000),
            ("SwapCached", 1_000),
            ("Active", 900_000),
            ("Inactive", 800_000),
            ("Zswap", 3_000),
            ("Zswapped", 9_000),
            ("Shmem", 204_800),
            ("KReclaimable", 50_000),
            ("Slab", 120_000),
            ("Percpu", 2_000),
            ("FileHugePages", 4_096),
        ]
    };
    let before = meminfo(6_144_000, 7_168_000);
    let after = meminfo(4_096_000, 6_144_000);
    let cpu = [
        ("20.00 40.00", "1000 20 500 4000 100 10 20 0 50 0", before),
        ("24.00 52.00", "1200 60 600 5200 140 15 25 10 80 10", before),
        (
            "32.50 69.00",
            "2300 160 900 6900 240 35 55 60 280 10",
            after,
        ),
        (
            "36.50 85.00",
            "2310 160 906 8484 240 35 55 60 280 10",
            after,
        ),
    ]
    .map(|(uptime, line, memory)| cpu_sample(uptime, line, 4, &memory));
    let processes = [
        process_sample(
            "20.00",
            4,
            &[
                (1, 5, "init", 300, 100),
                (120, 400, "Web Content", 800, 200),
                (130, 1000, "boot.sh", 90, 30),
            ],
        ),
        process_sample(
            "60.00",
            4,
            &[
                (1, 5, "init", 360, 140),
                (120, 400, "Web Content", 6000, 3000),
                (140, 5000, "late", 10, 0),
            ],
        ),
        process_sample(
            "100.00",
            4,
            &[
                (1, 5, "init", 400, 180),
                (120, 400, "Web Content", 12000, 5000),
                (140, 5000, "late", 40, 10),
            ],
        ),
    ];
    let first: &[Mapping] = &[("[heap]", 200, 0, 200), ("", 50, 0, 50), (LIBC, 300, 0, 8)];
    let memory = smaps(&[
        (1, first),
        (120, &[("[heap]", 1000, 24, 1000), (LIBC, 300, 0, 0)]),
        (140, &[(LIBC, 20, 0, 0), ("[anon:cache]", 5, 0, 5)]),
    ]);
    let dir = TempDir::new().expect("temporary directory");
    let directory = record_scenario(
        dir.path(),
        &["startup", "-t", "13"],
        &cpu,
        &processes,
        &[memory],
    );

    check(
        &directory,
        [
            &[CPU_HEADER, "Test_Main 31.82 32.06 0.00 50.00 4"],
            &[
                MEMORY_HEADER,
                "Test_Main 37.50 18.75 3000.00 1500.00 8000.00 4",
            ],
            &[
                TOP_HEADER,
                "120 Web_Content 200.00 16000 11200 4800 3",
                "1 init 2.25 180 100 80 3",
                "140 late 1.00 40 30 10 2",
            ],
            &[
                STARTUP_HEADER,
                "120 Web_Content 16.00 400 150.00 9000 60.00",
                "1 init 19.95 5 8.33 500 60.00",
                "130 boot.sh 10.00 1000 2.00 120 60.00",
                "140 late 10.00 5000 0.17 10 60.00",
            ],
            &[
                STARTUP_HEADER,
                "120 Web_Content 16.00 400 170.00 17000 100.00",
                "1 init 19.95 5 5.80 580 100.00",
                "130 boot.sh 10.00 1000 1.20 120 100.00",
                "140 late 10.00 5000 0.50 50 100.00",
            ],
            &[
                HEAP_TOTAL,
                "1 init 200 NaN NaN",
                "120 Web_Content 1024 NaN NaN",
            ],
            &[
                HEAP_DELTA,
                "1 init 200 NaN NaN",
                "120 Web_Content 1000 NaN NaN",
            ],
            &[ANON_TOTAL, "1 init 50 NaN NaN"],
            &[ANON_DELTA, "1 init 50 NaN NaN"],
            &[
                TOTAL,
                "1 init 550 NaN NaN",
                "120 Web_Content 1324 NaN NaN",
                "140 late 25 NaN NaN",
            ],
        ],
    );
}

/// An old kernel with 2 cores: no `guest_nice` and no `MemAvailable`.
///
/// | Interval | Seconds | Idle of 2 cores | Load | Busy ticks | All ticks |
/// |---|---|---|---|---|---|
/// | 1 | 4 | 4 of 8 s | 50 % | 400 | 800 |
/// | 2 | 4 | 2 of 8 s | 75 % | 600 | 800 |
/// | 3 | 8 | 12 of 16 s | 25 % | 416 | 1600 |
///
/// CPU load: (50 * 4 + 75 * 4 + 25 * 8) / 16; counter load: 1416 / 3200.
///
/// | ID, start | Name | 20.00 | 60.00 | 100.00 |
/// |---|---|---|---|---|
/// | 55, 1500 | busybox | 0/0 | 1500/500 | 1600/1000 |
/// | 1, 3 | init | 500/100 | 500/100 | 510/110 |
#[test]
fn an_old_kernel_with_two_cores() {
    let meminfo = |free, cached| {
        [
            ("MemTotal", 1_024_000),
            ("MemFree", free),
            ("Buffers", 51_200),
            ("Cached", cached),
            ("SwapCached", 0),
            ("Active", 300_000),
            ("Inactive", 200_000),
            ("Shmem", 51_200),
            ("Slab", 30_000),
        ]
    };
    let before = meminfo(512_000, 204_800);
    let after = meminfo(256_000, 307_200);
    let cpu = [
        ("20.00 10.00", "500 0 300 1000 50 5 10 0 0", before),
        ("24.00 14.00", "750 20 400 1400 70 7 18 0 0", before),
        ("28.00 16.00", "1150 20 550 1600 100 12 33 0 0", after),
        ("36.00 28.00", "1450 20 650 2784 116 12 33 0 0", after),
    ]
    .map(|(uptime, line, memory)| cpu_sample(uptime, line, 2, &memory));
    let processes = [
        ("20.00", (0, 0), (500, 100)),
        ("60.00", (1500, 500), (500, 100)),
        ("100.00", (1600, 1000), (510, 110)),
    ]
    .map(|(uptime, busybox, init)| {
        process_sample(
            uptime,
            2,
            &[
                (1, 3, "init", init.0, init.1),
                (55, 1500, "busybox", busybox.0, busybox.1),
            ],
        )
    });
    let memory = [
        smaps(&[
            (1, &[("[heap]", 100, 0, 100), (LIBC, 250, 0, 0)]),
            (55, &[("[heap]", 500, 0, 500), ("", 60, 0, 60)]),
        ]),
        smaps(&[
            (1, &[("[heap]", 130, 0, 130), (LIBC, 250, 0, 0)]),
            (55, &[("[heap]", 700, 100, 700), ("", 40, 0, 40)]),
        ]),
    ];
    let dir = TempDir::new().expect("temporary directory");
    let directory = record_scenario(
        dir.path(),
        &["base_load", "-t", "13"],
        &cpu,
        &processes,
        &memory,
    );

    check(
        &directory,
        [
            &[CPU_HEADER, "Test_Main 43.75 44.25 25.00 75.00 4"],
            &[
                MEMORY_HEADER,
                "Test_Main 62.50 37.50 625.00 375.00 1000.00 4",
            ],
            &[
                TOP_HEADER,
                "55 busybox 32.50 2600 1600 1000 3",
                "1 init 0.25 20 10 10 3",
            ],
            &[
                STARTUP_HEADER,
                "55 busybox 5.00 1500 33.33 2000 60.00",
                "1 init 19.97 3 10.00 600 60.00",
            ],
            &[
                STARTUP_HEADER,
                "55 busybox 5.00 1500 26.00 2600 100.00",
                "1 init 19.97 3 6.20 620 100.00",
            ],
            &[HEAP_TOTAL, "1 init 100 130 30", "55 busybox 500 800 300"],
            &[HEAP_DELTA, "1 init 100 130 30", "55 busybox 500 700 200"],
            &[ANON_TOTAL, "55 busybox 60 40 -20"],
            &[ANON_DELTA, "55 busybox 60 40 -20"],
            &[TOTAL, "1 init 350 380 30", "55 busybox 560 840 280"],
        ],
    );
}
