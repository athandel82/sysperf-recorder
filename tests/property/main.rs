//! Property tests: rules that hold for every text a device can answer with, tried on generated
//! texts. The seed is fixed, so every run tries the same ones.

use proptest::prelude::*;
use proptest::sample::{Index, select};
use proptest::test_runner::RngSeed;
use sysperf_recorder::{CpuSample, MemorySample, ProcessMemory, ProcessSample};

const CPU: &str = "10.0 2.0\ncpu 1 2 3 4\ncpu0 1 2 3 4\n";

/// A CPU, a memory and a process sample in one.
const TEXT: &str = "10.0 2.0\ncpu 1 2 3 4\ncpu0 1 2 3 4\nMemTotal: 8 kB\nMemFree: 4 kB\n\
                    === processes\n1 (init) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1\n";

const MEMORY: &str = "=== 7\n0-1 r-xp 0 0:0 0 /usr/a\nRss: 8 kB\nSwap: 4 kB\n\
                      === 8\n0-1 r-xp 0 0:0 0 [heap]\nRss: 8 kB\n=== unreadable\n";

/// The most bytes of a name a program can choose; the kernel cuts off the rest.
const NAME: usize = 15;

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: 2000,
        rng_seed: RngSeed::Fixed(20_261_222),
        // Would write a file next to the tests; the seed repeats a failure.
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

/// Texts made of the parts that mean something to a parser, and of others.
fn text(parts: usize) -> impl Strategy<Value = String> {
    let special = select(vec![
        "\n",
        " ",
        "(",
        ")",
        ") S 1",
        "7 (",
        "=== ",
        "=== 7\n",
        "/",
        ";",
        ":",
        " kB",
        "-",
        "cpu",
        "0",
        "18446744073709551616",
        "\t",
        "\r",
        "[",
        " (deleted)",
    ]);
    let part = prop_oneof![4 => special.prop_map(str::to_owned), 1 => any::<char>().prop_map(String::from)];
    prop::collection::vec(part, 0..parts).prop_map(|parts| parts.concat())
}

/// A process name: whatever a program can choose, often one that looks like another process.
fn name() -> impl Strategy<Value = String> {
    let false_process = (text(4), text(3)).prop_map(|(start, end)| format!("{start}\n7 ({end}"));
    prop_oneof![text(8), false_process].prop_map(|mut name| {
        name.truncate(name.floor_char_boundary(NAME));
        name
    })
}

fn stat(pid: u32, name: &str) -> String {
    format!("{pid} ({name}) S 0 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 2 1 1\n")
}

fn parse_all(text: &str) {
    let _ = CpuSample::parse(text);
    let _ = MemorySample::parse(text);
    let _ = ProcessSample::parse(text);
    let _ = ProcessMemory::parse(text);
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn no_text_makes_a_parser_panic(text in text(40)) {
        parse_all(&text);
        parse_all(&format!("{CPU}=== processes\n{text}"));
        parse_all(&format!("=== 7\n0-1 r-xp 0 0:0 0 {text}"));
    }

    #[test]
    fn no_edit_of_a_sample_makes_a_parser_panic(at in any::<Index>(), cut in 0..20_usize, new in text(4)) {
        for text in [TEXT, MEMORY] {
            let from = at.index(text.len());
            let to = text.len().min(from + cut);
            parse_all(&format!("{}{new}{}", &text[..from], &text[to..]));
        }
    }

    #[test]
    fn the_idle_share_is_a_percentage(
        times in prop::array::uniform4(prop_oneof![0.0..1000.0, any::<f64>().prop_filter("finite", |time| time.is_finite())]),
        cores in 1..9,
    ) {
        let lines: String = (0..cores).map(|core| format!("cpu{core} 1\n")).collect();
        let sample = |uptime: f64, idle: f64| {
            CpuSample::parse(&format!("{uptime} {idle}\ncpu 1 2 3 4\n{lines}")).expect("a valid sample")
        };
        let share = sample(times[0], times[1]).idle_share_since(&sample(times[2], times[3]));

        prop_assert_eq!(share.is_some(), times[0] > times[2]);
        prop_assert!(share.is_none_or(|share| share <= 100));
    }

    #[test]
    fn only_cpu_and_a_number_is_a_core(words in prop::collection::vec("cpu[0-9a-f]{1,3}|cpufreq|[a-z]{3}[0-9]", 0..6)) {
        let lines: String = words.iter().map(|word| format!("{word} 1 2 3 4\n")).collect();
        let sample = CpuSample::parse(&format!("{CPU}{lines}")).expect("a valid sample");

        let cores = words
            .iter()
            .filter(|word| word.strip_prefix("cpu").is_some_and(|n| n.parse::<u32>().is_ok()));
        prop_assert_eq!(sample.cores, 1 + cores.count());
    }

    #[test]
    fn a_process_name_changes_no_other_process(pid in 10..4_194_304_u32, name in name()) {
        let text = format!("{CPU}=== processes\n{}{}{}", stat(1, "init"), stat(pid, &name), stat(3, "sh"));

        let sample = ProcessSample::parse(&text).expect("a valid sample");

        let found: Vec<(u32, &str)> = sample.processes.iter().map(|one| (one.pid, one.name.as_str())).collect();
        if name.contains('\n') {
            // Its lines cannot be told apart, so the process is left out and counted.
            prop_assert_eq!(found, [(1, "init"), (3, "sh")]);
            prop_assert_eq!(sample.not_understood, 1 + name.matches('\n').count());
        } else {
            prop_assert_eq!(found, [(1, "init"), (pid, name.as_str()), (3, "sh")]);
            prop_assert_eq!(sample.not_understood, 0);
        }
    }

    #[test]
    fn a_library_keeps_its_name_and_its_memory(name in text(8), rss in any::<u64>(), swap in any::<u64>()) {
        // The kernel writes a line break as `\012` and marks a deleted file itself.
        let name = name.replace(['\n', '/'], "x") + "x";
        let text = format!("=== 7\n0-1 r-xp 0 0:0 0 /usr/{name}\nRss: {rss} kB\nSwap: {swap} kB\n");

        let processes = ProcessMemory::parse(&text).expect("a valid sample");

        prop_assert_eq!(processes.len(), 1);
        prop_assert_eq!(processes[0].libraries.len(), 1);
        let library = &processes[0].libraries[0];
        prop_assert_eq!(&library.library, &name);
        prop_assert_eq!(library.value("Rss"), Some(rss));
        prop_assert!(library.total().is_some_and(|total| total >= rss.max(swap)));
    }
}
