//! Target of the integration test `integration/examples_system.rs`; it lies beside `support/` as
//! `acceptance.rs` does.

#[path = "support/compare.rs"]
mod compare_support;
#[path = "support/example_device.rs"]
mod example_device;
#[path = "support/example_stories.rs"]
mod example_stories;
mod support;

#[path = "integration/examples_system.rs"]
mod examples;
