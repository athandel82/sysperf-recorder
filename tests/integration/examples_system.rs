//! The folders in `examples/` against what the program writes now, byte by byte, pictures included,
//! so that they cannot go stale: whole recordings of a scripted device, and the comparison of
//! `load` with `load-after`. No requirement link.
//!
//! `RENEW_EXAMPLES=1 cargo test --test examples_system` replaces the recorded folders instead.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use sysperf_recorder::{ConnectionError, DeviceConnection, Host};
use tempfile::TempDir;

use crate::compare_support::compare_of;
use crate::example_device::{ExampleDevice, Story};
use crate::example_stories::{short, stories};
use crate::support;

use support::report::{findings, verdict};
use support::{FakeClock, run_config};

/// The names and bytes of the files of a folder.
type Files = BTreeMap<String, Vec<u8>>;

const RENEW: &str = "RENEW_EXAMPLES=1 cargo test --test examples_system";

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples")
}

fn files_of(directory: &Path) -> Files {
    names(directory)
        .into_iter()
        .map(|name| {
            let bytes = fs::read(directory.join(&name)).expect("a file");
            (name, bytes)
        })
        .collect()
}

/// Records `story` with the program and returns the files of its result directory.
fn record(story: Story) -> Files {
    let dir = TempDir::new().expect("a temporary directory");
    let clock = FakeClock::at(story.start);
    let (folder, arguments) = (story.folder, story.args);
    let device = ExampleDevice::new(story, &clock);
    let connect = |_: &Host| -> Result<Box<dyn DeviceConnection>, ConnectionError> {
        Ok(Box::new(device.clone()))
    };
    let config = format!(
        "host:\n  name: synthetic-device\n  username: root\nresult_dir: {}\n",
        dir.path().join("result").display()
    );
    let mut args = vec!["test"];
    args.extend(arguments);

    let outcome = run_config(dir.path(), &config, &args, &connect, &clock);

    assert_eq!(outcome.code, 0, "{folder}: {}", outcome.err);
    files_of(outcome.result())
}

/// What `compare` writes about the two recordings, each in a directory named as its example.
fn comparison(before: &Files, after: &Files) -> Vec<u8> {
    let dir = TempDir::new().expect("a temporary directory");
    let (first, second) = (dir.path().join("load"), dir.path().join("load-after"));
    renew(&first, before);
    renew(&second, after);
    compare_of(&first, &second, &[]).into_bytes()
}

/// Each story, recorded once for all tests.
fn recordings() -> &'static BTreeMap<&'static str, Files> {
    static RECORDINGS: OnceLock<BTreeMap<&'static str, Files>> = OnceLock::new();
    RECORDINGS.get_or_init(|| {
        let mut recordings: BTreeMap<_, _> = stories()
            .into_iter()
            .map(|story| (story.folder, record(story)))
            .collect();
        let comparison = comparison(&recordings["load"], &recordings["load-after"]);
        if let Some(files) = recordings.get_mut("load-after") {
            files.insert("comparison.md".to_owned(), comparison);
        }
        recordings
    })
}

/// Whether the folders are to be replaced. Never in a coverage build, which is what checks them
/// before a commit: an exported variable must not hide a difference there.
#[allow(unexpected_cfgs)]
fn renewing() -> bool {
    !cfg!(coverage) && std::env::var_os("RENEW_EXAMPLES").is_some_and(|value| value == "1")
}

fn renew(directory: &Path, files: &Files) {
    fs::create_dir_all(directory).expect("own folder");
    for name in names(directory) {
        if !files.contains_key(&name) {
            fs::remove_file(directory.join(name)).expect("an old file");
        }
    }
    for (name, bytes) in files {
        fs::write(directory.join(name), bytes).expect("a writable folder");
    }
}

/// The files of which one side has none or other bytes.
fn differing(folder: &str, written: &Files, committed: &Files) -> Vec<String> {
    let all: BTreeSet<&String> = written.keys().chain(committed.keys()).collect();
    all.into_iter()
        .filter(|name| written.get(*name) != committed.get(*name))
        .map(|name| format!("{folder}/{name}"))
        .collect()
}

#[test]
fn the_recorded_examples_are_what_the_program_writes() {
    if renewing() {
        for (folder, files) in recordings() {
            renew(&examples().join(folder), files);
        }
        panic!("examples renewed, run again without RENEW_EXAMPLES");
    }

    let found: Vec<String> = recordings()
        .iter()
        .flat_map(|(folder, files)| {
            let committed = examples().join(folder);
            let committed = if committed.is_dir() {
                files_of(&committed)
            } else {
                Files::new()
            };
            differing(folder, files, &committed)
        })
        .collect();

    assert!(
        found.is_empty(),
        "examples differ: {found:?}; renew them with `{RENEW}`"
    );
}

/// The text of a file of a recorded example.
fn text(folder: &str, name: &str) -> String {
    String::from_utf8(recordings()[folder][name].clone()).expect("UTF-8")
}

#[test]
fn each_recorded_example_tells_its_story() {
    let short = text("short", "report.md");
    for expected in [
        "**✔ Healthy**",
        "Not checked: suspected leak.",
        "suspected leaks: fewer than 10 process samples",
    ] {
        assert!(short.contains(expected), "short: {expected}");
    }

    let report = text("top_compare", "report.md");
    assert!(report.contains("**✔ Healthy**"), "top_compare: verdict");
    let busiest = report
        .lines()
        .find(|line| line.starts_with("Output "))
        .expect("the output of top");
    assert!(
        busiest.contains("of 10:30:32, the busiest one"),
        "{busiest}"
    );
    // By its ID, without a name: no process sample holds it.
    assert!(report.contains("\n| – | 1380 |"), "top_compare: {report}");
    assert!(text("top_compare", "top.txt").contains("thumbnailer"));
    assert!(!text("top_compare", "sysProc.csv").contains("thumbnailer"));
    let largest = "| `hmi_shell` | 602 | 140.8 | 155.5 | +14.6 | 169.9 | 31 s |";
    assert!(report.contains(largest), "top_compare: {report}");

    let report = text("fsread_stress", "report.md");
    for expected in ["**⚠ Needs attention**", "**The CPU waits for the disk 21."] {
        assert!(report.contains(expected), "fsread_stress: {expected}");
    }

    let report = text("load", "report.md");
    assert_eq!(verdict(&report), "**⚠ Needs attention**", "load");
    let found = findings(&report);
    for (finding, start) in found.iter().zip([
        "`media_server` keeps growing: suspected leak",
        "`nav_engine` keeps growing: suspected leak",
        "CPU load at or above 80 %",
        "Swap use grew by",
        "`media_server` and `nav_engine` use",
    ]) {
        assert!(finding.starts_with(start), "load: {found:?}");
    }
    assert_eq!(found.len(), 5, "load: {found:?}");

    let report = text("startup", "report.md");
    assert_eq!(verdict(&report), "**✔ Healthy**", "startup");
    for expected in [
        "- Settled after",
        "`ota_agent` started last",
        "- suspected leaks: fewer than 10 process samples after the first 120 s of uptime",
        "- change of memory with swap and heap: only one snapshot with process memory",
    ] {
        assert!(report.contains(expected), "startup: {expected}");
    }

    let comparison = text("load-after", "comparison.md");
    assert_eq!(verdict(&comparison), "**⚠ Got worse**", "comparison");
    let found = findings(&comparison);
    for (finding, start) in found.iter().zip([
        "Lowest available memory fell",
        "Mean CPU load rose",
        "`sensor_hub` has a suspected leak",
        "`hmi_shell` uses 210.0 MB more memory",
        "`hmi_shell` uses",
    ]) {
        assert!(finding.starts_with(start), "comparison: {found:?}");
    }
    assert_eq!(found.len(), 5, "comparison: {found:?}");
    assert!(comparison.contains("Worse suspected leak: `sensor_hub`\n"));
}

/// The columns that are empty, 0 or `NaN` in every row of every example: no recording of such a
/// device can give them a value. `examples/README.md` says why.
const WITHOUT_VALUES: [(&str, &str); 5] = [
    ("sysStat.csv", "steal guest guest_nice"),
    (
        "sysMem.csv",
        "NFS_Unstable Bounce WritebackTmp VmallocChunk Unknown_1 Unknown_2 Unknown_3 Unknown_4 \
         Unknown_5 Unknown_6 Unknown_7 Unknown_8 Unknown_9 Unknown_10 Unknown_11 Unknown_12 \
         Unknown_13 Unknown_14 Unknown_15 Unknown_16 Unknown_17 Unknown_18 Unknown_19 Unknown_20",
    ),
    (
        "sysProc.csv",
        "itrealvalue nswap cnswap kstkesp kstkeip signal exit_code delayacct_blkio_ticks \
         guest_time cguest_time",
    ),
    (
        "sysSmaps.csv",
        "ShmemHugePages ShmemPmdMapped Shared_Hugetlb Private_Hugetlb",
    ),
    ("CpuLoad2.txt", "Steal_pct"),
];

/// A field of a table of an example.
struct Field {
    folder: &'static str,
    file: String,
    column: String,
    row: usize,
    value: String,
}

/// Every field of the CSV files, the KPI files, `CpuLoad2.txt` and `Memory.txt` of the examples.
fn fields() -> Vec<Field> {
    let mut fields = Vec::new();
    for (&folder, files) in recordings() {
        for file in files.keys() {
            let csv = file.ends_with(".csv");
            let table = csv
                || file.ends_with(".txt") && file.starts_with("KPI_")
                || file == "CpuLoad2.txt"
                || file == "Memory.txt";
            if !table {
                continue;
            }
            let text = text(folder, file);
            let split = |line: &str| -> Vec<String> {
                if csv {
                    // Each line ends with a separator: no column follows it.
                    let line = line.strip_suffix(';').unwrap_or(line);
                    line.split(';').map(str::to_owned).collect()
                } else {
                    line.split_whitespace().map(str::to_owned).collect()
                }
            };
            let mut lines = text.lines();
            let columns = split(lines.next().expect("the column names"));
            for (row, line) in lines.enumerate() {
                let values = split(line);
                assert_eq!(values.len(), columns.len(), "{folder}/{file}: {line}");
                fields.extend(columns.iter().zip(values).map(|(column, value)| Field {
                    folder,
                    file: file.clone(),
                    column: column.clone(),
                    row,
                    value,
                }));
            }
        }
    }
    fields
}

#[test]
fn only_the_explained_columns_of_the_examples_have_no_values() {
    let mut has_value: BTreeMap<(String, String), bool> = BTreeMap::new();
    for field in fields() {
        let number = field.value.parse::<f64>();
        let none = field.value.is_empty() || number.is_ok_and(|n| n == 0.0 || n.is_nan());
        *has_value.entry((field.file, field.column)).or_default() |= !none;
    }
    let found: BTreeSet<(String, String)> = has_value
        .into_iter()
        .filter_map(|(column, has)| (!has).then_some(column))
        .collect();
    let explained: BTreeSet<(String, String)> = WITHOUT_VALUES
        .iter()
        .flat_map(|(file, columns)| {
            columns
                .split_whitespace()
                .map(|column| ((*file).to_owned(), column.to_owned()))
        })
        .collect();

    assert_eq!(found, explained);
    let readme = fs::read_to_string(examples().join("README.md")).expect("the README");
    for (_, column) in explained {
        // Of the columns the program never fills, the first and the last stand for all.
        let inner =
            column.starts_with("Unknown_") && !["Unknown_1", "Unknown_20"].contains(&&*column);
        assert!(inner || readme.contains(&format!("`{column}`")), "{column}");
    }
}

#[test]
fn nan_stands_only_where_the_examples_explain_it() {
    let found: Vec<String> = fields()
        .into_iter()
        .filter(|field| field.value == "NaN")
        .filter(|field| {
            // The first CPU sample has none before it.
            let first_load = field.file == "CpuLoad2.txt" && field.row == 0;
            // A startup reads the memory of the processes once, at its end.
            let one_snapshot = field.folder == "startup"
                && field.file.starts_with("KPI_MemoryTop_")
                && (field.column.ends_with("_End") || field.column.ends_with("_Delta"));
            !first_load && !one_snapshot
        })
        .map(|field| {
            format!(
                "{}/{} {} row {}",
                field.folder, field.file, field.column, field.row
            )
        })
        .collect();

    assert_eq!(found, Vec::<String>::new());
}

#[test]
fn a_recording_of_a_story_is_the_same_every_time() {
    let again = record(short());

    assert_eq!(
        differing("short", &again, &recordings()["short"]),
        Vec::<String>::new()
    );
}

fn names(directory: &Path) -> BTreeSet<String> {
    fs::read_dir(directory)
        .expect("a directory")
        .map(|entry| {
            let name = entry.expect("an entry").file_name();
            name.into_string().expect("a UTF-8 name")
        })
        .collect()
}
