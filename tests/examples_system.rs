//! Target of the integration test `integration/examples_system.rs`; it lies beside `support/` as
//! `acceptance.rs` does.

#[path = "support/compare.rs"]
mod compare_support;
mod support;

#[path = "integration/examples_system.rs"]
mod examples;
