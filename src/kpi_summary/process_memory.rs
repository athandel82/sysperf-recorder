//! The memory of each process in the first and in the last snapshot of a recording.

use std::collections::{BTreeMap, HashMap};

use super::csv_table::Row;
use super::processes::{Process, ProcessRow, Snapshot};
use super::text_table;

/// What the rows of `sysProc.csv` say about the processes of the memory rows.
pub(super) struct Processes {
    /// The start time of the process with an ID in a snapshot.
    starts: HashMap<(Snapshot, u64), u64>,
    /// The last name of each process.
    names: HashMap<Process, String>,
}

/// What a row of `sysSmaps.csv` says about a library of a process, in kB.
pub(super) struct LibraryRow {
    pub(super) snapshot: Snapshot,
    process: Process,
    /// `KernelPageSize`. No KPI file needs it, only the report, so an unreadable value is missing
    /// and no error.
    pub(super) page_kb: Option<u64>,
    library: String,
    total: Option<u64>,
    anonymous: Option<u64>,
}

/// What one of the memory files holds.
#[derive(Debug, Clone, Copy)]
pub(super) enum Content {
    HeapTotal,
    HeapDelta,
    AnonTotal,
    AnonDelta,
    Total,
}

/// Each memory file, with the name its columns begin with; the names are the Python tool's.
const FILES: [(&str, &str, Content); 5] = [
    (
        "KPI_MemoryTop_HeapTotal.txt",
        "HeapTotal",
        Content::HeapTotal,
    ),
    (
        "KPI_MemoryTop_HeapDelta.txt",
        "HeapDelta",
        Content::HeapDelta,
    ),
    (
        "KPI_MemoryTop_AnonTotal.txt",
        "AnonTotal",
        Content::AnonTotal,
    ),
    (
        "KPI_MemoryTop_AnonDelta.txt",
        "AnonDelta",
        Content::AnonDelta,
    ),
    ("KPI_MemoryTop_Total.txt", "MemTotal", Content::Total),
];

/// The memory of a process; `None` where a snapshot does not hold it or a value is missing.
#[derive(Debug, PartialEq)]
pub(super) struct Change {
    pub(super) process: Process,
    pub(super) first: Option<u64>,
    pub(super) last: Option<u64>,
}

/// The memory of one process in one snapshot.
#[derive(Clone, Copy)]
struct InSnapshot {
    /// Whether the process has the memory asked for.
    found: bool,
    /// The sum over its libraries; `None` when one of them lacks the value.
    sum: Option<u64>,
}

impl Processes {
    pub(super) fn of(rows: &[ProcessRow]) -> Self {
        let mut starts = HashMap::new();
        let mut names = HashMap::new();
        for row in rows {
            let key = (row.snapshot.clone(), row.process.pid);
            let start = starts.entry(key).or_insert(row.process.start);
            // The memory is read after the list, so it is that of the later process.
            *start = row.process.start.max(*start);
            names.insert(row.process, row.name.clone());
        }
        Self { starts, names }
    }
}

impl LibraryRow {
    pub(super) fn read(row: &Row, processes: &Processes) -> Result<Self, String> {
        let snapshot = Snapshot::read(row)?;
        let pid = row.integer("ProcId")?;
        let key = (snapshot, pid);
        let Some(&start) = processes.starts.get(&key) else {
            return Err(format!(
                "a process of sysProc.csv with the ID {pid} in this snapshot"
            ));
        };
        Ok(Self {
            snapshot: key.0,
            process: Process { pid, start },
            page_kb: row
                .optional_integer("KernelPageSize")
                .ok()
                .flatten()
                .filter(|&size| size > 0),
            library: row.text("Library")?.to_owned(),
            total: row.optional_integer("Total")?,
            anonymous: row.optional_integer("Anonymous")?,
        })
    }
}

impl Content {
    /// The value of a row that counts in this file; `None` for a row that does not count. A heap
    /// or anonymous file counts the rows of its library, `Total` counts every row.
    ///
    /// @satisfies: REQ-KPI-008 -- response "in separate KPI files the heap memory and the anonymous
    ///     memory of each process"
    fn select(self, row: &LibraryRow) -> Option<Option<u64>> {
        let (library, value) = match self {
            Self::HeapTotal => ("[heap]", row.total),
            Self::HeapDelta => ("[heap]", row.anonymous),
            Self::AnonTotal => ("[anonymous]", row.total),
            Self::AnonDelta => ("[anonymous]", row.anonymous),
            Self::Total => return Some(row.total),
        };
        (row.library == library).then_some(value)
    }
}

/// The memory of each process that has it in the first or the last snapshot, by ID and start time.
/// With one snapshot only there is no last one.
///
/// @satisfies: REQ-KPI-007 -- response "the memory of each process in the first and in the last
///     snapshot of a recording"
pub(super) fn changes(content: Content, rows: &[LibraryRow]) -> Vec<Change> {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Vec::new();
    };
    let mut processes: BTreeMap<Process, [Option<InSnapshot>; 2]> = BTreeMap::new();
    for row in rows {
        let [in_first, in_last] = processes.entry(row.process).or_default();
        let place = if row.snapshot == first.snapshot {
            in_first
        } else if row.snapshot == last.snapshot {
            in_last
        } else {
            continue;
        };
        let memory = place.get_or_insert(InSnapshot {
            found: false,
            sum: Some(0),
        });
        if let Some(value) = content.select(row) {
            memory.found = true;
            memory.sum = memory.sum.zip(value).map(|(sum, v)| sum.saturating_add(v));
        }
    }
    processes
        .into_iter()
        .filter(|(_, snapshots)| snapshots.iter().flatten().any(|memory| memory.found))
        .map(|(process, snapshots)| {
            let [first, last] = snapshots.map(|memory| memory.and_then(|memory| memory.sum));
            Change {
                process,
                first,
                last,
            }
        })
        .collect()
}

/// The names of the memory files.
pub(super) fn file_names() -> impl Iterator<Item = &'static str> {
    FILES.iter().map(|(name, _, _)| *name)
}

/// The name and the content of each memory file; none for a recording without process memory.
pub(super) fn tables(rows: &[LibraryRow], processes: &Processes) -> Vec<(&'static str, String)> {
    if rows.is_empty() {
        return Vec::new();
    }
    FILES
        .iter()
        .map(|&(file, name, content)| (file, table(name, &changes(content, rows), processes)))
        .collect()
}

/// A memory file whose column names begin with `name`.
fn table(name: &str, changes: &[Change], processes: &Processes) -> String {
    let columns = ["Start", "End", "Delta"].map(|column| format!("{name}_{column}"));
    let [start, end, delta] = columns.each_ref().map(String::as_str);
    let number =
        |value: Option<i128>| value.map_or_else(|| "NaN".to_owned(), |value| value.to_string());
    let rows = changes.iter().map(|change| {
        let name = processes.names.get(&change.process);
        let difference = change.last.zip(change.first);
        [
            change.process.pid.to_string(),
            text_table::name(name.map_or("", String::as_str)),
            number(change.first.map(i128::from)),
            number(change.last.map(i128::from)),
            number(difference.map(|(last, first)| i128::from(last) - i128::from(first))),
        ]
    });
    text_table::render(["ProcId", "ProcName", start, end, delta], rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(uptime: &str, marker: &str) -> Snapshot {
        Snapshot::of(uptime, marker)
    }

    fn row(
        marker: &str,
        pid: u64,
        library: &str,
        total: Option<u64>,
        anonymous: Option<u64>,
    ) -> LibraryRow {
        LibraryRow {
            snapshot: snapshot("10.00", marker),
            process: Process { pid, start: 1 },
            page_kb: None,
            library: library.to_owned(),
            total,
            anonymous,
        }
    }

    fn change(pid: u64, first: Option<u64>, last: Option<u64>) -> Change {
        Change {
            process: Process { pid, start: 1 },
            first,
            last,
        }
    }

    #[test]
    fn with_one_snapshot_there_is_no_last_one() {
        let rows = [row("a", 1, "x", Some(5), None)];

        assert_eq!(changes(Content::Total, &rows), [change(1, Some(5), None)]);
    }

    #[test]
    fn the_marker_tells_snapshots_of_one_uptime_apart() {
        let rows = [
            row("a", 1, "x", Some(5), None),
            row("b", 1, "x", Some(100), None),
            row("c", 1, "x", Some(8), None),
        ];

        assert_eq!(
            changes(Content::Total, &rows),
            [change(1, Some(5), Some(8))]
        );
    }

    #[test]
    fn a_missing_value_leaves_no_sum() {
        let rows = [
            row("a", 1, "[heap]", Some(5), None),
            row("a", 1, "x", None, Some(1)),
        ];

        assert_eq!(changes(Content::HeapDelta, &rows), [change(1, None, None)]);
        assert_eq!(
            changes(Content::HeapTotal, &rows),
            [change(1, Some(5), None)]
        );
        assert_eq!(changes(Content::Total, &rows), [change(1, None, None)]);
    }

    #[test]
    fn of_one_id_listed_twice_the_later_process_counts() {
        let listed = |start| ProcessRow::of(snapshot("10.00", "a"), Process { pid: 1, start });
        for starts in [[3, 7], [7, 3]] {
            let processes = Processes::of(&starts.map(listed));

            assert_eq!(processes.starts.get(&(snapshot("10.00", "a"), 1)), Some(&7));
        }
    }

    #[test]
    fn a_process_without_a_name() {
        let processes = Processes::of(&[]);

        let text = table("X", &[change(1, Some(9), Some(2))], &processes);

        let fields: Vec<&str> = text.split_whitespace().skip(5).collect();
        assert_eq!(fields, ["1", "-", "9", "2", "-7"]);
    }
}
