//! The acceptance tests, with their unlinked edge cases: one target, one module per file of `acceptance/`,
//! except `ssh_security_system.rs`, which has a root file of its own.
//! It includes `support/` by the same path as the other root files, so that coverage does not count it once more.

#[path = "support/compare.rs"]
mod compare_support;
#[path = "support/program.rs"]
mod program;
mod support;

#[path = "acceptance/command_line_system.rs"]
mod command_line_system;
#[path = "acceptance/configuration_system.rs"]
mod configuration_system;
#[path = "acceptance/device_connection_system.rs"]
mod device_connection_system;
#[path = "acceptance/kpi_summary_system.rs"]
mod kpi_summary_system;
#[path = "acceptance/recorder_system.rs"]
mod recorder_system;
