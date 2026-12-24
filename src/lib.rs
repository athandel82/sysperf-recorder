//! Records CPU, memory and process data of Linux devices: the behaviour behind the `sysperf-recorder` program.

mod clock;
mod command_line;
mod configuration;
mod device_connection;
mod interrupt;
mod kpi_summary;
mod proc_data;
mod recorder;

pub use clock::{Clock, SystemClock};
pub use command_line::{Connect, Dlt, System, run};
pub use configuration::{
    AdbHost, ComparisonLimits, Configuration, ConfigurationError, Host, Limits, Password, SshHost,
};
pub use device_connection::{
    ConnectOptions, ConnectionError, DeviceConnection, DltReceiver, connect, dlt_receiver, restart,
};
pub use interrupt::{Interrupt, Interrupted};
pub use kpi_summary::{Summary, SummaryError, compare, summarise};
pub use proc_data::{
    CpuSample, LibraryMemory, MemorySample, ProcDataError, ProcessMemory, ProcessSample,
    ProcessStat, uptime,
};
pub use recorder::{Activity, Recorder, RecorderError, check_target};
