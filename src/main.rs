//! Records and analyses CPU, memory and process data of Linux devices.

use std::io;
use std::process::ExitCode;

use sysperf_recorder::{System, SystemClock, connect, run};

fn main() -> ExitCode {
    let code = run(
        std::env::args_os(),
        System {
            connect: &connect,
            clock: &SystemClock::new(),
            out: &mut io::stdout(),
            err: &mut io::stderr(),
        },
    );
    ExitCode::from(code)
}
