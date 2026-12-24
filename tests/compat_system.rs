//! Target of the integration test `integration/compat_system.rs`; it lies beside `support/` as
//! `acceptance.rs` does.

#[path = "support/file_tree.rs"]
mod file_tree;
#[path = "support/sample_device.rs"]
mod sample_device;
mod support;

#[path = "integration/compat_system.rs"]
mod tests;
