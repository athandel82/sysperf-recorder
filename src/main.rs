//! Records and analyses CPU, memory and process data of Linux devices.

use std::io;
use std::process::ExitCode;

use sysperf_recorder::{
    ConnectOptions, Interrupt, System, SystemClock, connect, dlt_receiver, run,
};

fn main() -> ExitCode {
    let interrupt = match Interrupt::on_signals() {
        Ok(interrupt) => interrupt,
        Err(error) => {
            eprintln!("error: cannot handle signals: {error}");
            return ExitCode::FAILURE;
        }
    };
    let options = ConnectOptions {
        interrupt: interrupt.clone(),
        ..ConnectOptions::default()
    };
    let code = run(
        std::env::args_os(),
        System {
            connect: &|host| connect(host, &options),
            dlt: &|host| dlt_receiver(host, &options),
            clock: &SystemClock::new(interrupt),
            out: &mut io::stdout(),
            err: &mut io::stderr(),
        },
    );
    ExitCode::from(code)
}
