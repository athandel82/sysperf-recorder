# Test Strategy — sysperf-recorder

**Status:** Proposed

Unit, component and acceptance tests exist. `tests/parity_system.rs` carries no requirement link: it checks a whole recording against
the Python tool's file names and column names, with a new and an old kernel. A folder or file marked "planned" is created with its first test; planned
folders are named relative to `tests/`.

## Test levels and entry points

| Level | Folder | Entry point | Run by |
|---|---|---|---|
| Unit | `src/` (`#[cfg(test)] mod tests`) | one domain function | `cargo test` |
| Component | `tests/component/` | the component's public interface | `cargo test` |
| Multi-component | planned: `multi_component/` | `run(args)` of the library, or the built binary | `cargo test` |
| Acceptance | top level of `tests/` (`<spec>_system.rs`; planned: `<spec>_component.rs`) | as for its kind | `cargo test` |
| E2E | planned: `e2e/` (`#[ignore]`) | the binary on a real system | on demand, `cargo test -- --ignored` |
| Fuzz (optional) | planned: `fuzz/` | the entry point under mutated seed inputs | not planned until there is an input |
| Compat (optional) | planned: `compat/` | the reader of a format another tool owns | not planned until there is one |

Each level's subfolder is one Cargo test target through its `main.rs`; `tests/support/` holds the shared fakes.

## External interfaces and their fakes

| External interface | Seam (where a test injects) | Fake (name and location) |
|---|---|---|
| Standard output and error | `System::out`, `System::err` passed to `run` | a `Vec<u8>` in the test |
| Device | `System::connect` (`Connect`), giving a `DeviceConnection` | `FakeDevice` in `tests/support/mod.rs`; `device_output` there answers as a healthy device and panics on a command the program is not known to run |
| SSH host | its address in the configuration, and `ConnectOptions` passed to `connect` (SSH files, time limits) | `SshServer` in `tests/support/ssh_server.rs`, in the test process on a free port of `127.0.0.1` |
| Clock | `System::clock` (`Clock`) | `FakeClock` in `tests/support/mod.rs` |
| Signals | `ConnectOptions::interrupt` and `SystemClock::new` | `Interrupt::trigger`; a real signal to the built program, which `tests/support/program.rs` runs, or to the test process after `Interrupt::on_signals` |

Every further external interface (process, network, file system outside the work tree, clock, hardware) gets one
trait, passed in by the caller, with its fake in `tests/support/`.

## Time budget

| Levels | Time budget per test | Time budget total |
|---|---|---|
| unit | 0.1 s | 60 s for all levels, build excluded |
| component | 1 s | (shared) |
| multi-component, acceptance | 5 s | (shared) |

The budgets are proposals; nothing enforces them yet.

## Coverage

This repository holds no check of the floor. The workspace it is developed in measures line coverage with the tests
before a commit, and fails below a floor.

- Measured levels: unit, component, acceptance, and multi-component once it exists.
- Floors: 96.5 percent of lines with the test files counted, 97.5 percent of the lines of `src/` alone (its unit tests
  included), both measured with `cargo llvm-cov`.
- Ratchet: only raise them.

## E2E scope

- What only a real system can show (real hardware, kernel or OS data, once the program reads any). Run on demand by
  the developer; no external service cost.

## Open gaps

- No per-test time report.
- No CI; the checks run only where a developer starts them.
