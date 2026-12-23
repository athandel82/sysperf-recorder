//! Target of the acceptance test `acceptance/ssh_security_system.rs`; it lies beside `support/` as `acceptance.rs` does.

#[path = "support/program.rs"]
mod program;
mod support;

#[path = "acceptance/ssh_security_system.rs"]
mod ssh_security;
