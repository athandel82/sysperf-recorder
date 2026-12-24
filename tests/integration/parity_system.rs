//! A recording against the Python tool's `perf_capture`: its file names, its column names, and
//! rows that fit them, on a new and on an old kernel.

use std::path::Path;

use sysperf_recorder::{ConnectionError, DeviceConnection, Host};
use tempfile::TempDir;

use crate::support;

use support::{
    FakeClock, FakeDevice, Outcome, directories, lines_of, local_config, process_sample, run_config,
};

// The headers of `resources/templates/*_template.csv` of the Python tool.
const STAT_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;user;nice;system;idle;iowait;irq;softirq;steal;guest;guest_nice;";
const MEMORY_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;MemTotal;MemFree;MemAvailable;Buffers;Cached;SwapCached;Active;Inactive;Active_anon;Inactive_anon;Active_file;Inactive_file;Unevictable;Mlocked;SwapTotal;SwapFree;Dirty;Writeback;AnonPages;Mapped;Shmem;Slab;SReclaimable;SUnreclaim;KernelStack;PageTables;NFS_Unstable;Bounce;WritebackTmp;CommitLimit;Committed_AS;VmallocTotal;VmallocUsed;VmallocChunk;Unknown_1;Unknown_2;Unknown_3;Unknown_4;Unknown_5;Unknown_6;Unknown_7;Unknown_8;Unknown_9;Unknown_10;Unknown_11;Unknown_12;Unknown_13;Unknown_14;Unknown_15;Unknown_16;Unknown_17;Unknown_18;Unknown_19;Unknown_20;";
const PROCESS_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;pid;comm;state;ppid;pgrp;session;tty_nr;tpgid;flags;minflt;cminflt;majflt;cmajflt;utime;stime;cutime;cstime;priority;nice;num_threads;itrealvalue;starttime;vsize;rss;rsslim;startcode;endcode;startstack;kstkesp;kstkeip;signal;blocked;sigignore;sigcatch;wchan;nswap;cnswap;exit_signal;processor;rt_priority;policy;delayacct_blkio_ticks;guest_time;cguest_time;start_data;end_data;start_brk;arg_start;arg_end;env_start;env_end;exit_code;";
const SMAPS_HEADER: &str = "host_time;marker;uptime;idle;idle_proc;ProcId;ProcName;Library;Size;KernelPageSize;MMUPageSize;Rss;Pss;Shared_Clean;Shared_Dirty;Private_Clean;Private_Dirty;Referenced;Anonymous;LazyFree;AnonHugePages;ShmemHugePages;ShmemPmdMapped;Shared_Hugetlb;Private_Hugetlb;Swap;SwapPss;Locked;Total;";

// The columns of `CpuLoad2.txt` and `Memory.txt` of the Python tool.
const CPU_PLOT_COLUMNS: &str = "Time_seconds System_pct User_pct Nice_pct SoftIRQ_pct IRQ_pct \
                                IOWait_pct Idle_pct Total_CPU_Load";
const MEMORY_PLOT_COLUMNS: &str = "Time_seconds MemTotal_MB MemUsed_MB MemReallyUsed_MB \
                                   MemFree_MB MemReallyAvailable_MB Buffers_MB Cached_MB \
                                   SwapTotal_MB SwapFree_MB SwapUsed_MB";

/// What differs between the devices.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kernel {
    New,
    /// Seven CPU counters, 44 fields of `stat`, no `MemAvailable`, and `smaps` without
    /// `LazyFree`, `ShmemHugePages` and `SwapPss`.
    Old,
}

fn cpu_lines(kernel: Kernel) -> &'static str {
    match kernel {
        Kernel::New => "cpu 11 12 13 14 15 16 17 18 19 20\ncpu0 1 2 3 4 5 6 7 8 9 10\n",
        Kernel::Old => "cpu 11 12 13 14 15 16 17\ncpu0 1 2 3 4 5 6 7\n",
    }
}

fn sample(kernel: Kernel) -> Result<String, ConnectionError> {
    let available = match kernel {
        Kernel::New => "MemAvailable: 103 kB\n",
        Kernel::Old => "",
    };
    Ok(format!(
        "1000.00 500.00\n{}MemTotal: 101 kB\nMemFree: 102 kB\n{available}Buffers: 104 kB\nCached: 105 kB\nShmem: 123 kB\nActive(anon): 109 kB\n\
         Inactive(anon): 110 kB\n",
        cpu_lines(kernel)
    ))
}

/// Two processes; the values after the name are 3, 4, ... in the order of the fields.
fn processes(kernel: Kernel) -> Result<String, ConnectionError> {
    let last = match kernel {
        Kernel::New => 52,
        Kernel::Old => 44,
    };
    let fields: Vec<String> = (4..=last).map(|field| field.to_string()).collect();
    let fields = fields.join(" ");
    let lines = format!("1 (Web Content) S {fields}\n2 (a) ;b) R {fields}\n");
    let answer = process_sample("1000.00 500.00", &lines)?;
    let (_, lines) = answer
        .split_once("=== processes\n")
        .expect("a process sample");
    Ok(format!(
        "1000.00 500.00\n{}=== processes\n{lines}",
        cpu_lines(kernel)
    ))
}

fn memory(kernel: Kernel) -> Result<String, ConnectionError> {
    let columns = SMAPS_HEADER.split_terminator(';').skip(8);
    let values: String = (1..)
        .zip(columns)
        .filter(|(_, field)| {
            kernel == Kernel::New || !["LazyFree", "ShmemHugePages", "SwapPss"].contains(field)
        })
        .filter(|(_, field)| *field != "Total")
        .map(|(value, field)| format!("{field}: {value} kB\n"))
        .collect();
    let mapping = |path: &str| format!("7f00-7f01 r-xp 00000000 08:02 1 {path}\n{values}");
    Ok(format!(
        "=== 1\n{}{}=== 2\n{}",
        mapping("/opt/My App/lib (1);x.so"),
        mapping("[heap]"),
        mapping("/usr/lib/libc.so.6"),
    ))
}

fn record(dir: &Path, scenario: &[&str], kernel: Kernel) -> Outcome {
    let device = FakeDevice::new([sample(kernel)])
        .answering("=== processes", [processes(kernel)])
        .answering("/smaps", [memory(kernel)]);
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(device.clone()))
    };
    let mut args = vec!["test"];
    args.extend(scenario);
    run_config(dir, &local_config(dir), &args, &connect, &FakeClock::new())
}

/// The rows of `file` as their fields, without the header.
fn rows(result: &Path, file: &str) -> Vec<Vec<String>> {
    lines_of(&result.join(file))
        .iter()
        .skip(1)
        .map(|row| row.split(';').map(str::to_owned).collect())
        .collect()
}

/// The value of the column `name` in the first row of `file`.
fn value(result: &Path, file: &str, name: &str) -> String {
    let header = lines_of(&result.join(file)).remove(0);
    let column = header
        .split(';')
        .position(|column| column == name)
        .expect("a column of that name");
    rows(result, file).remove(0).remove(column)
}

#[test]
fn a_recording_has_the_files_and_columns_of_the_python_tool() {
    for scenario in [&["base_load", "-t", "20"][..], &["short"][..]] {
        for kernel in [Kernel::New, Kernel::Old] {
            let case = format!("{scenario:?} {kernel:?}");
            // Given: a device whose names hold spaces, ')' and ';'
            let dir = TempDir::new().expect("temporary directory");

            // When: the scenario is recorded
            let outcome = record(dir.path(), scenario, kernel);

            // Then: the files written while recording are there; Python writes its summary
            // files into the same directory, which here the command `summary` does
            assert_eq!(outcome.code, 0, "{case}: {}", outcome.err);
            let result = outcome.result();
            let files: Vec<String> = directories(result)
                .iter()
                .map(|file| {
                    let name = file.file_name().expect("a name");
                    name.to_string_lossy().into_owned()
                })
                .collect();
            assert_eq!(
                files,
                [
                    "CpuLoad2.png",
                    "CpuLoad2.txt",
                    "KPI_CpuLoad.txt",
                    "KPI_MemoryTop_AnonDelta.txt",
                    "KPI_MemoryTop_AnonTotal.txt",
                    "KPI_MemoryTop_HeapDelta.txt",
                    "KPI_MemoryTop_HeapTotal.txt",
                    "KPI_MemoryTop_Total.txt",
                    "KPI_MemoryUsage.txt",
                    "KPI_ProcTop.txt",
                    "Memory.png",
                    "Memory.txt",
                    "report-memory-available.svg",
                    "report-process-memory.svg",
                    "report.md",
                    "sysMem.csv",
                    "sysProc.csv",
                    "sysSmaps.csv",
                    "sysStat.csv",
                    "test.log",
                    "testinfo.yaml",
                ],
                "{case}"
            );
            // Every file has the header of the Python tool, rows, and rows that fit the header
            for (file, header) in [
                ("sysStat.csv", STAT_HEADER),
                ("sysMem.csv", MEMORY_HEADER),
                ("sysProc.csv", PROCESS_HEADER),
                ("sysSmaps.csv", SMAPS_HEADER),
            ] {
                let lines = lines_of(&result.join(file));
                assert_eq!(lines[0], header, "{case}");
                assert!(lines.len() > 1, "{case}: {file} has no row");
                let separators = header.matches(';').count();
                assert!(
                    lines
                        .iter()
                        .all(|line| line.matches(';').count() == separators),
                    "{case}: {lines:?}"
                );
            }
            // And the values of the plots have the columns of the Python tool, in its order
            for (file, columns) in [
                ("CpuLoad2.txt", CPU_PLOT_COLUMNS),
                ("Memory.txt", MEMORY_PLOT_COLUMNS),
            ] {
                let header = lines_of(&result.join(file)).remove(0);
                let mut found = header.split_whitespace();
                for column in columns.split_whitespace() {
                    assert!(
                        found.any(|one| one == column),
                        "{case}: {file} lacks {column}: {header}"
                    );
                }
            }
            // And no value is under a wrong name
            let new = kernel == Kernel::New;
            let available = if new { "103" } else { "" };
            for (file, name, expected) in [
                ("sysMem.csv", "MemAvailable", available),
                ("sysMem.csv", "Active_anon", "109"),
                ("sysProc.csv", "utime", "14"),
                ("sysProc.csv", "starttime", "22"),
                ("sysSmaps.csv", "Pss", "5"),
                ("sysSmaps.csv", "Locked", "20"),
                ("sysStat.csv", "user", "11"),
                ("sysStat.csv", "softirq", "17"),
            ] {
                assert_eq!(value(result, file, name), expected, "{case}: {name}");
            }
            // The header of sysStat.csv has `idle` twice; the second is the counter
            assert_eq!(rows(result, "sysStat.csv")[0][8], "14", "{case}");
            let libraries: Vec<String> = rows(result, "sysSmaps.csv")
                .iter()
                .take(3)
                .map(|row| format!("{} {}", row[6], row[7]))
                .collect();
            assert_eq!(
                libraries,
                [
                    "Web Content [heap]",
                    "Web Content lib (1)_x.so",
                    "a) _b libc.so.6",
                ],
                "{case}"
            );
        }
    }
}
