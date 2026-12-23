//! The process memory sample: `/proc/[pid]/smaps` of several processes, added up per library.

use std::collections::BTreeMap;

use super::ProcDataError;

/// The fields of which a row holds the largest value: a sum of page sizes means nothing.
const PAGE_SIZES: [&str; 2] = ["KernelPageSize", "MMUPageSize"];

/// The memory of one process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessMemory {
    /// The process ID.
    pub pid: u32,
    /// Whether the device could read the memory of the process.
    pub readable: bool,
    /// The memory per library, ordered by library name; none when not readable or ended.
    pub libraries: Vec<LibraryMemory>,
}

/// The memory of all mappings of one library in one process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryMemory {
    /// The file name of the mapped path, a name such as `[heap]`, or `[anonymous]`.
    pub library: String,
    values: BTreeMap<String, u64>,
}

impl LibraryMemory {
    /// The value in kB of the field the kernel names `field`, if a mapping has it.
    pub fn value(&self, field: &str) -> Option<u64> {
        self.values.get(field).copied()
    }

    /// `Rss` plus `Swap`, the memory in use in RAM or swapped out; none without `Rss`.
    ///
    /// @satisfies: REQ-REC-017 -- response "the sum of the columns Rss and Swap"
    pub fn total(&self) -> Option<u64> {
        let rss = self.value("Rss")?;
        Some(rss.saturating_add(self.value("Swap").unwrap_or(0)))
    }

    fn add(&mut self, field: &str, value: u64) {
        let sum = self.values.entry(field.to_owned()).or_insert(0);
        *sum = if PAGE_SIZES.contains(&field) {
            (*sum).max(value)
        } else {
            sum.saturating_add(value)
        };
    }
}

/// A process whose lines are being read.
struct Section {
    pid: u32,
    readable: bool,
    ended: bool,
    libraries: BTreeMap<String, LibraryMemory>,
    /// The library of the mapping the value lines belong to.
    current: Option<String>,
}

impl Section {
    fn finish(self) -> ProcessMemory {
        let libraries = if self.readable && !self.ended {
            self.libraries.into_values().collect()
        } else {
            // What was read before the failure would be a sum that is too small.
            Vec::new()
        };
        ProcessMemory {
            pid: self.pid,
            readable: self.readable,
            libraries,
        }
    }
}

impl ProcessMemory {
    /// Parses lines `=== <pid>`, each followed by the `smaps` text of that process and, where
    /// that text is not all of its memory, by `=== unreadable` or `=== ended`. Both drop the
    /// values of the process; only the first makes it not readable.
    ///
    /// # Errors
    ///
    /// [`ProcDataError`] for text before the first process, a value line before the first mapping
    /// of its process, a value that is no number, or a `===` line without a process ID.
    pub fn parse(text: &str) -> Result<Vec<Self>, ProcDataError> {
        let mut processes = Vec::new();
        let mut section: Option<Section> = None;
        // Not `lines`: a path may end with a carriage return, which belongs to its name.
        for line in text.split('\n').filter(|line| !line.is_empty()) {
            if let Some(mark) = line.strip_prefix("=== ") {
                if mark == "unreadable" || mark == "ended" {
                    let Some(section) = &mut section else {
                        return Err(ProcDataError::new("a line '=== <pid>'", line));
                    };
                    if mark == "ended" {
                        section.ended = true;
                    } else {
                        section.readable = false;
                    }
                    continue;
                }
                let Ok(pid) = mark.parse() else {
                    return Err(ProcDataError::new("a line '=== <pid>'", line));
                };
                let next = Section {
                    pid,
                    readable: true,
                    ended: false,
                    libraries: BTreeMap::new(),
                    current: None,
                };
                processes.extend(section.replace(next).map(Section::finish));
                continue;
            }
            let Some(section) = &mut section else {
                return Err(ProcDataError::new("a line '=== <pid>'", line));
            };
            // First, so that a path ending in ' kB' is not taken for a value.
            if let Some(path) = mapping_path(line) {
                let library = library_name(path);
                section
                    .libraries
                    .entry(library.to_owned())
                    .or_insert_with(|| LibraryMemory {
                        library: library.to_owned(),
                        values: BTreeMap::new(),
                    });
                section.current = Some(library.to_owned());
                continue;
            }
            // Other lines, such as `VmFlags`, hold no size.
            let Some(value) = line.strip_suffix(" kB") else {
                continue;
            };
            let parsed = value
                .split_once(':')
                .and_then(|(field, number)| Some((field, number.trim().parse().ok()?)));
            let Some((field, number)) = parsed else {
                return Err(ProcDataError::new("a line '<field>: <number> kB'", line));
            };
            let Some(library) = section
                .current
                .as_ref()
                .and_then(|name| section.libraries.get_mut(name))
            else {
                return Err(ProcDataError::new("a mapping before its values", line));
            };
            library.add(field, number);
        }
        processes.extend(section.map(Section::finish));
        Ok(processes)
    }
}

/// The path of a mapping line `<from>-<to> <rights> <offset> <device> <inode> [<path>]`; `None`
/// for any other line.
fn mapping_path(line: &str) -> Option<&str> {
    let hex = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_hexdigit());
    let (from, to) = line.split_whitespace().next()?.split_once('-')?;
    if !hex(from) || !hex(to) {
        return None;
    }
    // The path is all that follows, with the spaces it holds.
    let mut rest = line;
    for _ in 0..5 {
        rest = rest
            .trim_start()
            .trim_start_matches(|c: char| !c.is_whitespace());
    }
    Some(rest.trim_start_matches([' ', '\t']))
}

/// The library a mapping of `path` counts for.
fn library_name(path: &str) -> &str {
    let path = path.strip_suffix(" (deleted)").unwrap_or(path);
    if path.is_empty() {
        "[anonymous]"
    } else if path.starts_with('[') {
        // Names of the kernel, which may hold a path themselves.
        path
    } else {
        path.rsplit_once('/').map_or(path, |(_, name)| name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "00400000-00452000 r-xp 00000000 08:02 173521";

    fn parse(text: &str) -> Vec<ProcessMemory> {
        ProcessMemory::parse(text).expect("a valid text")
    }

    #[test]
    fn a_library_is_named_after_the_file_of_the_mapped_path() {
        for (path, library) in [
            ("      /usr/lib/libc.so.6", "libc.so.6"),
            ("  /a b/lib;x.so (deleted)", "lib;x.so"),
            ("  /opt/My App/my  lib.so ", "my  lib.so "),
            ("  /memfd:x (deleted)", "memfd:x"),
            ("  anon_inode:[perf_event]", "anon_inode:[perf_event]"),
            (
                "  [anon:dalvik-/system/x.art]",
                "[anon:dalvik-/system/x.art]",
            ),
            ("  [vsyscall]", "[vsyscall]"),
            ("  [heap]", "[heap]"),
            ("", "[anonymous]"),
            (" ", "[anonymous]"),
            // The kernel writes a line break of a file name as `\012`.
            ("  /tmp/a\\012=== 9", "a\\012=== 9"),
            ("  /tmp/=== 9", "=== 9"),
            ("  /tmp/x === unreadable", "x === unreadable"),
            ("  /tmp/Rss: 5 kB", "Rss: 5 kB"),
            ("  /tmp/1-2 r-xp", "1-2 r-xp"),
            ("  /tmp/cr\r", "cr\r"),
        ] {
            let processes = parse(&format!("=== 7\n{HEAD}{path}\nRss: 4 kB\n"));

            assert_eq!(processes.len(), 1, "{path}");
            let libraries = &processes[0].libraries;
            assert_eq!(libraries.len(), 1, "{path}");
            assert_eq!(libraries[0].library, library, "{path}");
            assert_eq!(libraries[0].value("Rss"), Some(4), "{path}");
        }
    }

    #[test]
    fn only_a_line_that_starts_with_an_address_range_is_a_mapping() {
        for (range, mapping) in [
            ("00400000-7fffABCD", true),
            ("0-f", true),
            ("-f", false),
            ("0-", false),
            ("0x1-f", false),
            ("0-0xf", false),
            ("0", false),
        ] {
            let line = format!("{range} r-xp 00000000 08:02 1 /a");

            assert_eq!(mapping_path(&line), mapping.then_some("/a"), "{range}");
        }
    }

    #[test]
    fn values_are_added_up_per_library_and_page_sizes_are_the_largest() {
        let text = format!(
            "=== 7\n{HEAD} /b\nKernelPageSize: 4 kB\nMMUPageSize: 64 kB\nRss: 1 kB\n\
             THPeligible:    0\nVmFlags: rd ex \n{HEAD} /a\nRss: 100 kB\n\
             {HEAD} /x/b\nKernelPageSize: 2048 kB\nMMUPageSize: 4 kB\nRss: 2 kB\nSwap: 8 kB\n"
        );

        let libraries = &parse(&text)[0].libraries;

        let names: Vec<&str> = libraries.iter().map(|one| one.library.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        let b = &libraries[1];
        assert_eq!(b.value("KernelPageSize"), Some(2048));
        assert_eq!(b.value("MMUPageSize"), Some(64));
        assert_eq!(b.value("Rss"), Some(3));
        assert_eq!(b.value("Swap"), Some(8));
        assert_eq!(b.value("LazyFree"), None);
        assert_eq!(b.total(), Some(11));
        assert_eq!(libraries[0].total(), Some(100));
    }

    #[test]
    fn a_library_without_rss_has_no_total() {
        let libraries = &parse(&format!("=== 7\n{HEAD}\nSwap: 8 kB\n"))[0].libraries;

        assert_eq!(libraries[0].total(), None);
    }

    #[test]
    fn a_process_can_be_unreadable_or_have_no_mapping() {
        let text = format!("=== 1\n=== unreadable\n=== 2\n=== 3\n{HEAD}\n=== unreadable\n");

        let processes = parse(&text);

        let found: Vec<(u32, bool, usize)> = processes
            .iter()
            .map(|one| (one.pid, one.readable, one.libraries.len()))
            .collect();
        assert_eq!(found, [(1, false, 0), (2, true, 0), (3, false, 0)]);
        assert_eq!(parse(""), []);
    }

    #[test]
    fn an_ended_process_has_no_library_and_is_not_unreadable() {
        let text = format!("=== 1\n{HEAD}\nRss: 4 kB\n=== ended\n=== 2\n{HEAD}\nRss: 4 kB\n");

        let processes = parse(&text);

        let found: Vec<(u32, bool, usize)> = processes
            .iter()
            .map(|one| (one.pid, one.readable, one.libraries.len()))
            .collect();
        assert_eq!(found, [(1, true, 0), (2, true, 1)]);
    }

    #[test]
    fn rejects_text_that_is_no_process_memory_sample() {
        for (text, cause) in [
            (format!("{HEAD}\n=== 1\n"), "'=== <pid>'"),
            ("=== unreadable\n".to_owned(), "'=== <pid>'"),
            ("=== ended\n".to_owned(), "'=== <pid>'"),
            ("=== one\n".to_owned(), "'=== <pid>'"),
            ("=== 1\nRss: 4 kB\n".to_owned(), "a mapping before"),
            (
                format!("=== 1\n{HEAD}\n=== 2\nRss: 4 kB\n"),
                "a mapping before",
            ),
            (format!("=== 1\n{HEAD}\nRss: four kB\n"), "<number> kB"),
            (format!("=== 1\n{HEAD}\nRss 4 kB\n"), "<number> kB"),
            (format!("=== 1\n{HEAD}\nRss: -4 kB\n"), "<number> kB"),
        ] {
            let error = ProcessMemory::parse(&text).expect_err(&text).to_string();

            assert!(error.contains(cause), "{cause}: {error}");
            assert_eq!(error.lines().count(), 1, "{error}");
        }
    }
}
