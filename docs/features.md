# Feature Catalogue: sysperf-recorder

Every ID starts with `FEAT-SYSPERF`.

## `FEAT-SYSPERF-RECORD` Recording (Experimental)

Record how a device behaves during a test.

| ID | Sub-feature | Status | Capabilities | Surfaces |
|---|---|---|---|---|
| `FEAT-SYSPERF-RECORD-SCENARIO` | Scenarios | Experimental | run a named scenario for a given time; record a device from its start; find its results; see what was recorded and how it ended; compare the recording with `top`; put a load on the storage; go on after a lost connection | `test`, `--file`, `host.reconnect`, `testinfo.yaml`, `test.log`, `top.txt` |
| `FEAT-SYSPERF-RECORD-DLT` | DLT recording | Experimental | keep the DLT messages of a device while it starts | `--dlt`, `Startup_Log.dlt` |
| `FEAT-SYSPERF-RECORD-CPU` | CPU recording | Experimental | record the CPU counters and idle share over time | `sysStat.csv` |
| `FEAT-SYSPERF-RECORD-MEMORY` | Memory recording | Experimental | record the memory use of the device over time | `sysMem.csv` |
| `FEAT-SYSPERF-RECORD-PROCESS` | Process recording | Experimental | see what each process used over time; find the library that uses memory | `sysProc.csv`, `sysSmaps.csv`, `--no-memory` |
| `FEAT-SYSPERF-RECORD-CONFIG` | Configuration | Experimental | set the device and the place of the results | `config.yaml` |

## `FEAT-SYSPERF-SUMMARY` Summary (Experimental)

Get the few numbers that describe a recording.

| ID | Sub-feature | Status | Capabilities | Surfaces |
|---|---|---|---|---|
| `FEAT-SYSPERF-SUMMARY-CPU` | CPU load | Experimental | see how busy the device was in each phase; see when it was busy and with what | `test`, `summary`, `KPI_CpuLoad.txt`, `CpuLoad2.png`, `CpuLoad2.txt` |
| `FEAT-SYSPERF-SUMMARY-MEMORY` | Memory usage | Experimental | see how much memory was used in each phase; see how the memory changed | `test`, `summary`, `KPI_MemoryUsage.txt`, `Memory.png`, `Memory.txt` |
| `FEAT-SYSPERF-SUMMARY-PROCESS` | Process KPIs | Experimental | find the processes that use the most CPU time; find the processes that use the most CPU time while the device starts; see whose memory grows | `test`, `summary`, `KPI_ProcTop.txt`, `KPI_StartupTop_*.txt`, `KPI_MemoryTop_*.txt` |
| `FEAT-SYSPERF-SUMMARY-REPORT` | Report | Experimental | see at a glance whether the device is healthy and what to look at first; see whose memory keeps growing; see which processes hold the most memory, and when; set the limits; see when a problem began; compare with `top`; see how the startup went | `test`, `summary`, `summary --config`, `config.yaml` section `limits`, `report.md`, `report-*.svg`, `top.txt` |
| `FEAT-SYSPERF-SUMMARY-COMPARE` | Comparison | Experimental | see what got worse against another recording; see why two recordings cannot be compared; set the limits | `compare`, `compare --config`, `config.yaml` section `comparison`, `comparison.md` |

## `FEAT-SYSPERF-DEVICE` Devices (Experimental)

Choose the device to record, and restart it.

| ID | Sub-feature | Status | Capabilities | Surfaces |
|---|---|---|---|---|
| `FEAT-SYSPERF-DEVICE-LOCAL` | This machine | Experimental | record the machine the program runs on | `host.connection: local` |
| `FEAT-SYSPERF-DEVICE-SSH` | SSH device | Experimental | record a device over the network; trust only known host keys | `host.connection: ssh`, `known_hosts` |
| `FEAT-SYSPERF-DEVICE-ADB` | ADB device | Experimental | record a device attached through adb; choose one of several | `host.connection: adb`, `host.serial` |
