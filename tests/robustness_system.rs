//! Target of the integration test `integration/robustness_system.rs`; it lies beside `support/` as `acceptance.rs` does.

#[path = "support/program.rs"]
mod program;
mod support;

#[path = "integration/robustness_system.rs"]
mod robustness;
