//! Target of the integration test `integration/scenarios_system.rs`; it lies beside `support/` as `acceptance.rs` does.

#[path = "support/program.rs"]
mod program;
mod support;

#[path = "integration/scenarios_system.rs"]
mod scenarios;
