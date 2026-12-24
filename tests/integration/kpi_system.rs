//! Every KPI file of the recordings of two made-up devices, with different kernels and numbers of
//! cores, compared line by line with values calculated by hand. It carries no requirement link.

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use crate::support;

use support::kpi::{
    Listed, Mapping, cpu_lines, cpu_sample, device_a_samples, record_scenario, rows_of, smaps,
    stat_lines, summary,
};

const LIBC: &str = "/usr/lib/libc.so.6";

/// The KPI files in the order in which they are printed.
const FILES: [&str; 14] = [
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
    "CpuLoad2.txt",
    "CpuLoad2.png",
    "Memory.txt",
    "Memory.png",
];

fn process_sample(uptime: &str, cores: usize, listed: &[Listed]) -> String {
    format!(
        "{uptime} 1.00\n{}=== processes\n{}",
        cpu_lines("1 2 3 4", cores),
        stat_lines(listed)
    )
}

/// Summarises the recording and compares the printed list and every line of every KPI file; a
/// picture, for which no line is expected, is only listed and not empty.
fn check(directory: &Path, expected: [&[&str]; 14]) {
    let (code, out, err) = summary(directory);

    assert_eq!((code, err.as_str()), (0, ""));
    // The report is printed after them; `report_system.rs` checks it.
    let paths: String = FILES
        .iter()
        .chain(&[
            "report-cpu-load.svg",
            "report-memory-available.svg",
            "report-process-cpu.svg",
            "report.md",
        ])
        .map(|name| format!("{}\n", directory.join(name).display()))
        .collect();
    assert_eq!(out, paths);
    for (file, lines) in FILES.into_iter().zip(expected) {
        if file.ends_with(".png") {
            let size = fs::metadata(directory.join(file)).expect("a picture").len();
            assert!(size > 0, "{file}");
        } else {
            assert_eq!(rows_of(directory, file), lines, "{file}");
        }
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
const CPU_PLOT: &str = "Time_seconds System_pct User_pct Nice_pct SoftIRQ_pct IRQ_pct IOWait_pct \
                        Steal_pct Idle_pct Total_CPU_Load Uptime_Seconds";
const MEMORY_PLOT: &str = "Time_seconds MemTotal_MB MemUsed_MB MemReallyUsed_MB MemFree_MB \
                           MemReallyAvailable_MB Buffers_MB Cached_MB SwapTotal_MB SwapFree_MB \
                           SwapUsed_MB Uptime_Seconds";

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
    let cpu = device_a_samples();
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
            &[
                CPU_PLOT,
                "0.00 NaN NaN NaN NaN NaN NaN NaN NaN NaN 20.00",
                "4.00 6.25 12.50 2.50 0.31 0.31 2.50 0.62 75.00 25.00 24.00",
                "12.50 8.82 32.35 2.94 0.88 0.59 2.94 1.47 50.00 50.00 32.50",
                "16.50 0.38 0.62 0.00 0.00 0.00 0.00 0.00 99.00 1.00 36.50",
            ],
            &[],
            &[
                MEMORY_PLOT,
                "0.00 8000.00 2000.00 1000.00 6000.00 7000.00 100.00 1000.00 2000.00 1000.00 1000.00 20.00",
                "4.00 8000.00 2000.00 1000.00 6000.00 7000.00 100.00 1000.00 2000.00 1000.00 1000.00 24.00",
                "12.50 8000.00 4000.00 2000.00 4000.00 6000.00 100.00 1000.00 2000.00 500.00 1500.00 32.50",
                "16.50 8000.00 4000.00 2000.00 4000.00 6000.00 100.00 1000.00 2000.00 500.00 1500.00 36.50",
            ],
            &[],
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
            &[
                CPU_PLOT,
                "0.00 NaN NaN NaN NaN NaN NaN NaN NaN NaN 20.00",
                "4.00 12.50 31.25 2.50 1.00 0.25 2.50 0.00 50.00 50.00 24.00",
                "8.00 18.75 50.00 0.00 1.88 0.62 3.75 0.00 25.00 75.00 28.00",
                "16.00 6.25 18.75 0.00 0.00 0.00 1.00 0.00 74.00 26.00 36.00",
            ],
            &[],
            &[
                MEMORY_PLOT,
                "0.00 1000.00 500.00 300.00 500.00 700.00 50.00 200.00 NaN NaN NaN 20.00",
                "4.00 1000.00 500.00 300.00 500.00 700.00 50.00 200.00 NaN NaN NaN 24.00",
                "8.00 1000.00 750.00 450.00 250.00 550.00 50.00 300.00 NaN NaN NaN 28.00",
                "16.00 1000.00 750.00 450.00 250.00 550.00 50.00 300.00 NaN NaN NaN 36.00",
            ],
            &[],
        ],
    );
}
