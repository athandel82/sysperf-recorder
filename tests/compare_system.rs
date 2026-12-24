//! Target of the integration test `integration/compare_system.rs`; it lies beside `support/` as
//! `acceptance.rs` does.

#[path = "support/compare.rs"]
mod compare_support;
mod support;

#[path = "integration/compare_system.rs"]
mod compare;
