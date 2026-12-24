//! The reports in `examples/` against what `summary` writes now from their recordings: the file names
//! and the text files (`report.md` and its
//! charts among them), so that these cannot go stale. The content of the pictures is not compared, so a
//! changed drawing leaves them stale until they are made again. It carries no requirement link.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use tempfile::TempDir;

use crate::support;

use support::kpi::summary;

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
    for example in ["load", "startup"] {
        let committed = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(example);
        let copy = TempDir::new().expect("a temporary directory");
        for name in RECORDING {
            fs::copy(committed.join(name), copy.path().join(name)).expect("a recording file");
        }

        let (code, _, err) = summary(copy.path());

        assert_eq!((code, err.as_str()), (0, ""), "{example}");
        assert_eq!(names(copy.path()), names(&committed), "{example}");
        // Pictures are not compared: their values are in the text file written with each.
        for name in names(&committed).iter().filter(|name| {
            [".txt", ".md", ".svg"]
                .iter()
                .any(|end| name.ends_with(end))
        }) {
            let read = |directory: &Path| fs::read_to_string(directory.join(name)).expect("text");
            assert_eq!(read(copy.path()), read(&committed), "{example}/{name}");
        }
    }
}
