//! Records and analyses CPU, memory and process data of Linux devices.

use std::io;
use std::process::ExitCode;

use sysperf_recorder::{ConnectOptions, System, SystemClock, connect, run};

fn main() -> ExitCode {
    let options = ConnectOptions::default();
    let code = run(
        std::env::args_os(),
        System {
            connect: &|host| connect(host, &options),
            clock: &SystemClock::new(),
            out: &mut io::stdout(),
            err: &mut io::stderr(),
        },
    );
    ExitCode::from(code)
}
