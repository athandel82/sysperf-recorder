# sysperf-recorder

Records CPU, memory and process data of Linux devices and summarises it. Rust successor of the Python tool
`perf_capture`.

## Conventions

- One crate: a library (`src/lib.rs`) with the behaviour and a thin binary (`src/main.rs`). A component is a top-level
  module; it exposes its interface with `pub use` from `lib.rs`.
- Simple first: no option, layer, trait or dependency without a present need. A trait marks an external interface that a
  test fakes (device connection, clock).
- Parsing and calculation are pure functions over text and values; input and output stay at the edge.
- `/proc` fields are read by the kernel's field name wherever it gives one, never by position alone.
- Errors: typed in the library, with the file, host or field they concern; the binary prints one line and exits non-zero.
  No `unwrap`, `expect`, `panic!`, string slice or index that can panic outside tests; no silently dropped `Result`.
- Never log or store a password.
- Comments say why, not what. Every public item has rustdoc.

## Commands

- `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt`
- Stricter lints for product code, tests excluded: `cargo clippy --lib --bins -- -D warnings -D clippy::expect_used
  -D clippy::panic -D clippy::unreachable -D clippy::todo -D clippy::unimplemented -D clippy::dbg_macro
  -D clippy::indexing_slicing -D clippy::string_slice -D clippy::mem_forget -D clippy::exit -D unreachable_pub
  -D clippy::print_stdout`
- End-to-end tests against this machine (`tests/e2e/`, about 15 s): `cargo test -- --ignored`

## Documentation

- Before changing a component, read `docs/architecture.md` and the component's card in `docs/components/`.
- Before writing tests, read `docs/test-strategy.md`.
- A change updates the documents it affects in the same commit.
