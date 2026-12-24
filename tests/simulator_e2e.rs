//! Target of the integration test `integration/simulator_e2e.rs`; it lies beside `support/` as
//! `acceptance.rs` does.

#[path = "support/device_model.rs"]
mod device_model;
#[path = "support/file_tree.rs"]
mod file_tree;
#[path = "support/program.rs"]
mod program;
#[path = "support/simulator.rs"]
mod simulator;
mod support;

#[path = "integration/simulator_e2e.rs"]
mod tests;
