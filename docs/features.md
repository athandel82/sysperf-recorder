# Feature Catalogue: sysperf-recorder

Every ID starts with `FEAT-SYSPERF`.

## `FEAT-SYSPERF-RECORD` Recording (Experimental)

Record how a device behaves during a test.

| ID | Sub-feature | Status | Capabilities | Surfaces |
|---|---|---|---|---|
| `FEAT-SYSPERF-RECORD-SCENARIO` | Scenarios | Experimental | run a named scenario for a given time; find its results; see what was recorded and how it ended | `test`, `testinfo.yaml`, `test.log` |
| `FEAT-SYSPERF-RECORD-CPU` | CPU recording | Experimental | record the CPU counters and idle share over time | `sysStat.csv` |
| `FEAT-SYSPERF-RECORD-MEMORY` | Memory recording | Experimental | record the memory use of the device over time | `sysMem.csv` |
| `FEAT-SYSPERF-RECORD-PROCESS` | Process recording | Experimental | see what each process used over time; find the library that uses memory | `sysProc.csv`, `sysSmaps.csv`, `--no-memory` |
| `FEAT-SYSPERF-RECORD-CONFIG` | Configuration | Experimental | set the device and the place of the results | `config.yaml` |

## `FEAT-SYSPERF-DEVICE` Devices (Experimental)

Choose the device to record.

| ID | Sub-feature | Status | Capabilities | Surfaces |
|---|---|---|---|---|
| `FEAT-SYSPERF-DEVICE-LOCAL` | This machine | Experimental | record the machine the program runs on | `host.connection: local` |
| `FEAT-SYSPERF-DEVICE-SSH` | SSH device | Experimental | record a device over the network; trust only known host keys | `host.connection: ssh`, `known_hosts` |
