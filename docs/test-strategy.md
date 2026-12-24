# Test Strategy — sysperf-recorder

**Status:** Proposed

Unit, component, property, integration, acceptance and end-to-end tests exist. Acceptance tests carry a requirement link
and lie in `tests/acceptance/`; unlinked edge cases of the same entry point stay beside them. The integration tests in
`tests/integration/` run whole recordings: `simulator_e2e.rs` runs the built program with each scenario against a
simulated device in a process of its own, over SSH, and compares the rows and KPI files with the load that device
simulates, also across a restart, a lost connection and an unexpected restart; despite its name it is an integration
test, run by default, because the device is a fake; `compat_system.rs` records and summarises the samples of
`tests/samples/`: of one load in the form of five kernels it compares every KPI file with values calculated by hand, and
it records every sample folder it finds, also the one collected in a container, comparing the CSV files with the sample's own files. It also runs
`tools/collect-sample.sh`, which makes such a folder, on this machine, on a made-up device and with a hostile `top` and a
`sed` that masks nothing; `SYSPERF_ROOT` puts a folder in front of the `/proc` and `/etc/issue` the script reads;
`parity_system.rs` checks one against the Python tool's file names and column names, with a new and an old kernel; `scenarios_system.rs` runs the built program with each scenario over a local, an
SSH and an ADB connection; `kpi_system.rs` compares every line of every KPI file of two recordings, with a new kernel on
4 cores and an old one on 2, with values calculated by hand; `robustness_system.rs` checks that a failed or interrupted
recording ends with a message and exit status 1 and can still be summarised, and that one goes on after a short loss of
the SSH connection; `examples_system.rs` checks every file in
`examples/`, pictures included, byte by byte against a new recording of `ExampleDevice` and the comparison of two of
them; it checks that each report still tells its story, that only the columns it lists have no value in any example,
and that `NaN` stands only where `examples/README.md` explains it. `report_system.rs` checks `report.md` on the examples, on failed, interrupted and partial recordings and with hostile names, mostly on result files that `tests/support/report.rs` writes. SVG charts are tested as text: coordinates of single marks
calculated by hand, and which files exist; their look is checked by eye when the drawing changes. `compare_system.rs` checks
`comparison.md` on the examples and on pairs of result files that differ in one thing. `tests/e2e/` records this machine with the built program
over a local connection, keeps one core busy meanwhile and checks the KPI files against its own readings of `/proc`. It
needs only this machine, about 15 seconds, and touches nothing outside it. A folder or file marked "planned" is created
with its first test; planned folders are named relative to `tests/`.

## Test levels and entry points

| Level | Folder | Entry point | Run by |
|---|---|---|---|
| Unit | `src/` (`#[cfg(test)] mod tests`) | one domain function | `cargo test` |
| Component | `tests/component/` | the component's public interface | `cargo test` |
| Integration | `tests/integration/` | `run(args)` of the library, or the built binary | `cargo test` |
| Acceptance | `tests/acceptance/` (`<spec>_system.rs`; planned: `<spec>_component.rs`) | as for its kind | `cargo test` |
| E2E | `tests/e2e/` (`#[ignore]`) | the binary on a real system | on demand and in the audit gate, `cargo test -- --ignored` |
| Property | `tests/property/` | the public parsers on generated texts | `cargo test` |
| Fuzz (optional) | planned: `fuzz/` | the entry point under mutated seed inputs | not planned until there is an input |
| Compat | `tests/integration/compat_system.rs` with `tests/samples/` | `run(args)` of the library on a `SampleDevice`; a further sample needs only its folder | `cargo test` |

In `component/`, `property/` and `e2e/` the folder is one Cargo test target through its `main.rs`. The acceptance
tests are one target, `tests/acceptance.rs`, except `ssh_security_system`, which like each integration file has a
target of its name, `tests/<name>.rs`. These
root files only name the modules (those of `simulator_e2e` and `compat_system` also the fakes only they use): a new file needs its line there,
or it never runs. They lie beside `tests/support/`,
which holds the shared fakes, and include it by one path, so that coverage does not count the support code once more.

A property test states a rule that holds for every text and tries it on generated ones. Its seed is fixed, so every run
tries the same texts, and it writes no regression file: a text that once failed becomes a row of a unit test.

## External interfaces and their fakes

| External interface | Seam (where a test injects) | Fake (name and location) |
|---|---|---|
| Standard output and error | `System::out`, `System::err` passed to `run` | a `Vec<u8>` in the test |
| Device | `System::connect` (`Connect`), giving a `DeviceConnection` | `FakeDevice` in `tests/support/mod.rs`; `device_output` there answers as a healthy device and panics on a command the program is not known to run |
| SSH host | its address in the configuration, and `ConnectOptions` passed to `connect` (SSH files, time limits) | `SshServer` in `tests/support/ssh_server.rs`, in the test process on a free port of `127.0.0.1` |
| Simulated device (SSH host with changing load) | its address in the configuration | `SimulatedDevice` in `tests/support/simulator.rs`, a process of its own; its model, pure functions of the uptime, in `tests/support/device_model.rs`. It runs each command text with `sh` on a tree of the model's files: a command that names an absolute path outside the tree, other than `/dev/null`, or `..` is refused and not run, as are other constructs that could leave it; `PATH` holds only fakes and wrappers of the few real programs the commands need. This checks the text and is no sandbox. In `simulator_e2e.rs` the built program runs with failing `reboot`, `sync`, `tee`, `dd` and `top` first in its `PATH`, so that a fault that ran device commands here would not restart this machine or drop its page cache |
| Device of the examples | `System::connect` | `ExampleDevice` in `tests/support/example_device.rs`: it answers each command in Rust, as a pure function of the story in `tests/support/example_stories.rs` and of `FakeClock`, runs no `sh` and panics on an unknown command |
| Device with the files of a kernel generation | `System::connect` | `SampleDevice` in `tests/support/sample_device.rs`: it runs each command text, checked as for the simulated device (`tests/support/file_tree.rs`), on the tree of a sample folder and answers `top` with a file of the sample. `PATH` holds only wrappers of `cat` and `grep`. With `SAMPLE_BUSYBOX=<path of a BusyBox>` the wrappers and the shell are that BusyBox, also for the tests of the collection script; no test run sets it, so this run is started by hand |
| ADB device (the `adb` program) | `ConnectOptions::adb`, passed to `connect` | `fake_adb` in `tests/support/adb.rs`: a shell script that notes its arguments and by default runs the device command with `sh` |
| Programs of the device, for the built program | `PATH` and `HOME` of the program | scripts that `tests/integration/scenarios_system.rs` writes with `fake_program` and puts first in `PATH`: `cat` (answers the uptime), `reboot`, `top`, `sync`, `tee`, `dd`, `fake_adb` and, with `--dlt`, `fake_dlt`; over SSH, that file's `ssh_server` answers each command with what `sh` gives with that `PATH`. No test runs a real `reboot` or drops the page cache |
| DLT daemon (the `dlt-receive` program) | `System::dlt`, and `ConnectOptions::dlt_receive` passed to `dlt_receiver` | `fake_dlt` in `tests/support/dlt.rs`: a shell script that notes its arguments and then runs the body of the test |
| Clock | `System::clock` (`Clock`) | `FakeClock` in `tests/support/mod.rs` |
| Signals | `ConnectOptions::interrupt` and `SystemClock::new` | `Interrupt::trigger`; a real signal to the built program, which `tests/support/program.rs` runs, or to the test process after `Interrupt::on_signals` |

Every further external interface (process, network, file system outside the work tree, clock, hardware) gets one
trait, passed in by the caller, with its fake in `tests/support/`.

## Time budget

| Levels | Time budget per test | Time budget total |
|---|---|---|
| unit | 0.1 s | 60 s for all levels, build excluded |
| component, property | 1 s | (shared) |
| integration, acceptance | 5 s | (shared) |

The budgets are proposals; nothing enforces them yet. Exception: the budget of a test of `simulator_e2e.rs` is 30
seconds, as the program records in real time; the tests run side by side. That is a budget, not a time limit: a test
there waits up to 120 seconds for the program to end.

## Waiting and time

- A test never depends on a fixed time to pass: it waits for a condition, such as a file, a row or a call of a fake.
  A fixed pause is allowed only before an interrupt, so that the work under test has begun: the test also passes when
  the interrupt comes earlier, and the pause is far shorter than any time limit the test checks.
- A time limit that is not the behaviour under test is generous: 30 seconds in `tests/support/program.rs`, 120 seconds
  for the program's end in `simulator_e2e.rs`.
- A test on real time checks a lower limit; an upper one only where the time is the behaviour under test.
- A test in real time compares with the uptimes the simulated device logged, never with planned sample times.
- A test that acts while the program runs holds the program at that point, for example in a device command, instead of
  checking afterwards that it was in time.

## Coverage

This repository holds no check of the floor. The workspace it is developed in measures line coverage with the tests
before a commit, and fails below a floor.

- Measured levels: unit, component, property, integration and acceptance.
  End-to-end tests are not measured: they are left out of the coverage build (`#![cfg(not(coverage))]`).
- Floors: 96.5 percent of lines with the test files counted, 98 percent of the lines of `src/` alone (its unit tests
  included), both measured with `cargo llvm-cov`.
- Ratchet: only raise them.

## Plots

A plot is tested in two ways: its values as text, from the text file written with it, and single pixels at places
calculated from the layout: the colour a sample has there. When the layout changes, the constants of those calculations
change with it. The one exception is the pictures of `examples/`: like every file there, they are compared byte
by byte, so that the committed ones cannot go stale.

## E2E scope

- What only a real system can show (real hardware, kernel or OS data): so far a recording of this machine and its KPIs
  (`tests/e2e/`). Run on demand by the developer; no external service cost.

## Open gaps

- No per-test time report.
- No CI; the checks run only where a developer starts them.
