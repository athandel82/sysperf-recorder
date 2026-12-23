# Test Strategy — sysperf-recorder

**Status:** Proposed

Unit, component, property, integration, acceptance and end-to-end tests exist. Acceptance tests carry a requirement link
and lie in `tests/acceptance/`; unlinked edge cases of the same entry point stay beside them. The integration tests in
`tests/integration/` run whole recordings: `parity_system.rs` checks one against the Python tool's file names and column
names, with a new and an old kernel; `scenarios_system.rs` runs the built program with each scenario over a local, an
SSH and an ADB connection; `kpi_system.rs` compares every line of every KPI file of two recordings, with a new kernel on
4 cores and an old one on 2, with values calculated by hand; `robustness_system.rs` checks that a failed or interrupted
recording ends with a message and exit status 1 and can still be summarised, and that one goes on after a short loss of
the SSH connection; `examples_system.rs` checks that the reports in
`examples/` are what `summary` writes from their recordings, in their file names and text files (not in the content of
the pictures). `tests/e2e/` records this machine with the built program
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
| Compat (optional) | planned: `compat/` | the reader of a format another tool owns | not planned until there is one |

In `component/`, `property/` and `e2e/` the folder is one Cargo test target through its `main.rs`. The acceptance
tests are one target, `tests/acceptance.rs`, except `ssh_security_system`, which like each integration file has a
target of its name, `tests/<name>.rs`. These
root files only name the modules: a new file needs its line there, or it never runs. They lie beside `tests/support/`,
which holds the shared fakes, and include it by one path, so that coverage does not count the support code once more.

A property test states a rule that holds for every text and tries it on generated ones. Its seed is fixed, so every run
tries the same texts, and it writes no regression file: a text that once failed becomes a row of a unit test.

## External interfaces and their fakes

| External interface | Seam (where a test injects) | Fake (name and location) |
|---|---|---|
| Standard output and error | `System::out`, `System::err` passed to `run` | a `Vec<u8>` in the test |
| Device | `System::connect` (`Connect`), giving a `DeviceConnection` | `FakeDevice` in `tests/support/mod.rs`; `device_output` there answers as a healthy device and panics on a command the program is not known to run |
| SSH host | its address in the configuration, and `ConnectOptions` passed to `connect` (SSH files, time limits) | `SshServer` in `tests/support/ssh_server.rs`, in the test process on a free port of `127.0.0.1` |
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

The budgets are proposals; nothing enforces them yet.

## Waiting and time

- A test never depends on a fixed time to pass: it waits for a condition, such as a file, a row or a call of a fake.
  A fixed pause is allowed only before an interrupt, so that the work under test has begun: the test also passes when
  the interrupt comes earlier, and the pause is far shorter than any time limit the test checks.
- A time limit that is not the behaviour under test is generous: 30 seconds in `tests/support/program.rs`.
- A test on real time checks a lower limit; an upper one only where the time is the behaviour under test.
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
calculated from the layout: the colour a sample has there. A picture is never compared as a whole. When the layout
changes, the constants of those calculations change with it.

## E2E scope

- What only a real system can show (real hardware, kernel or OS data): so far a recording of this machine and its KPIs
  (`tests/e2e/`). Run on demand by the developer; no external service cost.

## Open gaps

- No per-test time report.
- No CI; the checks run only where a developer starts them.
