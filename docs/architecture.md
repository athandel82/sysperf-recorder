# Architecture — sysperf-recorder

Component cards are in [components/](components/). A component imports only layers below its own.
What is read from a device and run on it, per kernel generation: [compatibility.md](compatibility.md).

| Layer (top to bottom) | Components | Role |
|---|---|---|
| Entry | [command_line](components/command_line.md) | Arguments, messages, exit code |
| Recording and summary | [recorder](components/recorder.md), [kpi_summary](components/kpi_summary.md) | One recording: files and timing; KPI files and report of a recording, comparison of two |
| Device | [device_connection](components/device_connection.md) | The one seam to the device |
| Time | [clock](components/clock.md) | Date, monotonic time and waiting |
| Foundation | [configuration](components/configuration.md), [proc_data](components/proc_data.md), [interrupt](components/interrupt.md) | Settings; parsing and calculation of `/proc` text; signals |

The library (`src/lib.rs`) re-exports each interface. The binary (`src/main.rs`) only builds a `System`
from the real connection, DLT receiver, clock, standard output and standard error, registers the interrupt signals, calls `run` and
exits.
