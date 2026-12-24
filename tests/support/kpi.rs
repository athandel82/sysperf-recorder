//! Shared by the tests of the summary: fake `/proc` answers, recordings and the KPI files.

use std::fs;
use std::path::{Path, PathBuf};

use sysperf_recorder::{ConnectionError, DeviceConnection, Host};

use super::{FakeClock, FakeDevice, directories, lines_of, local_config, run_args, run_config};

/// The KPI files of the plots, in the order in which they are printed.
pub const PLOT_FILES: [&str; 4] = ["CpuLoad2.txt", "CpuLoad2.png", "Memory.txt", "Memory.png"];

/// Whether `name` is a file that the summary writes.
pub fn is_kpi_file(name: &str) -> bool {
    name.starts_with("KPI_")
        || PLOT_FILES.contains(&name)
        || name == "report.md"
        || name.starts_with("report-")
}

/// The `cpu` line of the device and one `cpu<N>` line per core.
pub fn cpu_lines(line: &str, cores: usize) -> String {
    let each: String = (0..cores).map(|n| format!("cpu{n} 1 2 3 4\n")).collect();
    format!("cpu  {line}\n{each}")
}

/// One answer of the sample command: `/proc/uptime`, the `cpu` lines and `/proc/meminfo`.
pub fn cpu_sample(uptime: &str, line: &str, cores: usize, meminfo: &[(&str, u64)]) -> String {
    let memory: String = meminfo
        .iter()
        .map(|(field, value)| format!("{field}: {value:>10} kB\n"))
        .collect();
    format!("{uptime}\n{}{memory}", cpu_lines(line, cores))
}

/// The samples of device A: a new kernel with 4 cores, recorded while it starts.
///
/// | Interval | Seconds | Idle of 4 cores | Load | Busy ticks | All ticks | Used swap |
/// |---|---|---|---|---|---|---|
/// | 1 | 4 | 12 of 16 s | 25 % | 400 | 1600 | 1000 MB |
/// | 2 | 8.5 | 17 of 34 s | 50 % | 1700 | 3400 | 1500 MB |
/// | 3 | 4 | 16 of 16 s | 0 % | 16 | 1600 | 1500 MB |
pub fn device_a_samples() -> [String; 4] {
    let meminfo = |free, available, swap_free| {
        [
            ("MemTotal", 8_192_000),
            ("MemFree", free),
            ("MemAvailable", available),
            ("Buffers", 102_400),
            ("Cached", 1_024_000),
            ("SwapCached", 1_000),
            ("Active", 900_000),
            ("Inactive", 800_000),
            ("SwapTotal", 2_048_000),
            ("SwapFree", swap_free),
            ("Zswap", 3_000),
            ("Zswapped", 9_000),
            ("Shmem", 204_800),
            ("KReclaimable", 50_000),
            ("Slab", 120_000),
            ("Percpu", 2_000),
            ("FileHugePages", 4_096),
        ]
    };
    let before = meminfo(6_144_000, 7_168_000, 1_024_000);
    let after = meminfo(4_096_000, 6_144_000, 512_000);
    [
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
    .map(|(uptime, line, memory)| cpu_sample(uptime, line, 4, &memory))
}

/// The size and the pixels, row by row, of a PNG file without transparency.
pub fn picture(file: &Path) -> Picture {
    let data = std::io::BufReader::new(fs::File::open(file).expect("a picture"));
    let mut reader = png::Decoder::new(data).read_info().expect("a PNG file");
    let mut bytes = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut bytes).expect("a picture");
    assert_eq!(info.color_type, png::ColorType::Rgb);
    Picture {
        width: info.width,
        height: info.height,
        pixels: bytes
            .as_chunks::<3>()
            .0
            .iter()
            .map(|pixel| u32::from_be_bytes([0, pixel[0], pixel[1], pixel[2]]))
            .collect(),
    }
}

/// A decoded picture; a colour is `0xRRGGBB`.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pixels: Vec<u32>,
}

impl Picture {
    pub fn at(&self, x: u32, y: u32) -> u32 {
        assert!(x < self.width && y < self.height, "({x}, {y})");
        self.pixels[(y * self.width + x) as usize]
    }
}

/// A process in one process sample: ID, start time, name, `utime` and `stime`.
pub type Listed = (u32, u64, &'static str, u64, u64);

/// The `stat` lines of processes that have memory of their own.
pub fn stat_lines(processes: &[Listed]) -> String {
    processes
        .iter()
        .map(|(pid, start, name, user, system)| {
            // The fields from `state` on: `utime` is the 12th, `starttime` the 20th, then `vsize`.
            let mut fields = vec!["0".to_owned(); 22];
            fields[0] = "S".to_owned();
            fields[11] = user.to_string();
            fields[12] = system.to_string();
            fields[19] = start.to_string();
            fields[20] = "4096".to_owned();
            format!("{pid} ({name}) {}\n", fields.join(" "))
        })
        .collect()
}

/// A mapping of `smaps`: the path as the kernel writes it, `Rss`, `Swap` and `Anonymous` in kB.
pub type Mapping = (&'static str, u64, u64, u64);

/// The answer to the memory command; a process without mappings cannot be read.
pub fn smaps(processes: &[(u32, &[Mapping])]) -> String {
    let mut text = String::new();
    for (pid, mappings) in processes {
        text.push_str(&format!("=== {pid}\n"));
        if mappings.is_empty() {
            text.push_str("=== unreadable\n");
        }
        for (path, rss, swap, anonymous) in *mappings {
            text.push_str(&format!(
                "55d0c0000000-55d0c0001000 rw-p 00000000 00:00 0 {path}\nRss: {rss} kB\nSwap: {swap} kB\nAnonymous: {anonymous} kB\n"
            ));
        }
    }
    text
}

pub fn summary(directory: &Path) -> (u8, String, String) {
    let connect = |_: &_| panic!("a summary needs no device");
    let directory = directory.to_str().expect("UTF-8 path");
    run_args(&["summary", directory], &connect, &FakeClock::new())
}

/// Removes the KPI files that `test` wrote, so that a test sees only those of its own summary.
pub fn without_kpi_files(directory: &Path) -> PathBuf {
    for file in directories(directory) {
        let name = file.file_name().expect("a name").to_string_lossy();
        if is_kpi_file(&name) {
            fs::remove_file(&file).expect("own directory");
        }
    }
    directory.to_owned()
}

/// The fields of the lines of a KPI file.
pub fn fields(file: &Path) -> Vec<Vec<String>> {
    lines_of(file)
        .iter()
        .map(|line| line.split_whitespace().map(str::to_owned).collect())
        .collect()
}

/// The lines of a KPI file as their fields, joined by one space.
pub fn rows_of(directory: &Path, name: &str) -> Vec<String> {
    fields(&directory.join(name))
        .iter()
        .map(|line| line.join(" "))
        .collect()
}

/// Runs `test` with `args`, the scenario first, on a local connection to a fake device and returns
/// the result directory. `cpu_samples` and `process_samples` are whole answers of the sample and of
/// the process command; `memory` answers the memory commands, the fake's own answer if empty.
pub fn record_scenario(
    dir: &Path,
    args: &[&str],
    cpu_samples: &[String],
    process_samples: &[String],
    memory: &[String],
) -> PathBuf {
    fs::create_dir_all(dir).expect("own directory");
    let mut device = FakeDevice::new(cpu_samples.iter().cloned().map(Ok))
        .answering("=== processes", process_samples.iter().cloned().map(Ok));
    if !memory.is_empty() {
        device = device.answering("/smaps", memory.iter().cloned().map(Ok));
    }
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(device.clone()))
    };
    let mut all = vec!["test"];
    all.extend(args);
    let outcome = run_config(dir, &local_config(dir), &all, &connect, &FakeClock::new());
    assert_eq!(outcome.code, 0, "{}", outcome.err);
    without_kpi_files(outcome.result())
}
