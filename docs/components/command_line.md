# command_line

- **Responsibility** — Reads the arguments, runs the scenario and its phases or the summary, prints messages, sets the exit code. Knows no `/proc` and no file format.
- **Purpose** — One place where user input and errors meet the user.
- **Interface**
  - Entry: run — the program passes its arguments and a System, and gets the exit code
  - Type: System, Connect — the device connection, clock and output streams a command uses
  - Command: sysperf-recorder test base_load — run by the user, with `-n/--name`, `-t/--time`, `-c/--config`, `--no-memory`
  - Command: sysperf-recorder test short — the same phases, 40 seconds without `-t`
  - Command: sysperf-recorder test top_compare — the same phases, with the output of `top` in `top.txt`
  - Command: sysperf-recorder test fsread_stress — the same phases while the device reads the file of `-f/--file`
  - Command: sysperf-recorder summary — run by the user, with the result directory
- **Collaborators**
  - configuration — settings
  - device_connection — error and connection type
  - capture_session — records
  - kpi_summary — calculates the KPI files
- **External packages** — `clap`, `thiserror`
- **Decisions**
  - The device connection, clock and output streams a command uses enter through `System` — a test replaces them without patching.
