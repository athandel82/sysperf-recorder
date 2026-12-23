//! Records CPU, memory and process data of Linux devices: the behaviour behind the `sysperf-recorder` program.

mod capture_session;
mod clock;
mod command_line;
mod configuration;
mod device_connection;
mod interrupt;
mod kpi_summary;
mod proc_data;

pub use capture_session::{Activity, CaptureError, CaptureSession, check_target};
pub use clock::{Clock, SystemClock};
pub use command_line::{Connect, Dlt, System, run};
pub use configuration::{AdbHost, Configuration, ConfigurationError, Host, Password, SshHost};
pub use device_connection::{
    ConnectOptions, ConnectionError, DeviceConnection, DltReceiver, connect, dlt_receiver, restart,
};
pub use interrupt::{Interrupt, Interrupted};
pub use kpi_summary::{Summary, SummaryError, summarise};
pub use proc_data::{
    CpuSample, LibraryMemory, MemorySample, ProcDataError, ProcessMemory, ProcessSample,
    ProcessStat, uptime,
};
