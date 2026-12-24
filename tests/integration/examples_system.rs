//! The folders in `examples/` against what the program writes now, byte by byte, pictures included,
//! so that they cannot go stale. `short`, `top_compare` and `fsread_stress` are whole recordings of
//! a scripted device; of `load`, `startup` and `load-after` only what `summary` and `compare` write
//! from their recordings. No requirement link.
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

use support::kpi::summary;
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

/// Each story, recorded once for all tests.
fn recordings() -> &'static BTreeMap<&'static str, Files> {
    static RECORDINGS: OnceLock<BTreeMap<&'static str, Files>> = OnceLock::new();
    RECORDINGS.get_or_init(|| {
        stories()
            .into_iter()
            .map(|story| (story.folder, record(story)))
            .collect()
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

    let report = text("fsread_stress", "report.md");
    for expected in ["**⚠ Needs attention**", "**The CPU waits for the disk 21."] {
        assert!(report.contains(expected), "fsread_stress: {expected}");
    }
}

#[test]
fn a_recording_of_a_story_is_the_same_every_time() {
    let again = record(short());

    assert_eq!(
        differing("short", &again, &recordings()["short"]),
        Vec::<String>::new()
    );
}

/// The files of a result directory that a recording writes: the input of `summary`.
const RECORDING: [&str; 6] = [
    "sysStat.csv",
    "sysMem.csv",
    "sysProc.csv",
    "sysSmaps.csv",
    "testinfo.yaml",
    "test.log",
];

fn names(directory: &Path) -> BTreeSet<String> {
    fs::read_dir(directory)
        .expect("a directory")
        .map(|entry| {
            let name = entry.expect("an entry").file_name();
            name.into_string().expect("a UTF-8 name")
        })
        .collect()
}

#[test]
fn the_examples_are_what_summary_writes_from_their_recordings() {
    // Each with the example it is compared with.
    for (example, earlier) in [
        ("load", None),
        ("startup", None),
        ("load-after", Some("load")),
    ] {
        let examples = examples();
        let committed = examples.join(example);
        let dir = TempDir::new().expect("a temporary directory");
        // The comparison shows the name of the directory.
        let copy = dir.path().join(example);
        fs::create_dir(&copy).expect("own directory");
        for name in RECORDING {
            fs::copy(committed.join(name), copy.join(name)).expect("a recording file");
        }

        let (code, _, err) = summary(&copy);

        assert_eq!((code, err.as_str()), (0, ""), "{example}");
        if let Some(earlier) = earlier {
            compare_of(&examples.join(earlier), &copy, &[]);
        }
        let found = differing(example, &files_of(&copy), &files_of(&committed));
        assert_eq!(found, Vec::<String>::new());
    }
}
