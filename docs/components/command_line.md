# command_line

- **Responsibility** — Reads the arguments, runs the scenario, prints messages, sets the exit code. Knows no `/proc` and no file format.
- **Purpose** — One place where user input and errors meet the user.
- **Interface**
  - Entry: run — the program passes its arguments and a System, and gets the exit code
  - Type: System, Connect — the device connection, clock and output streams a command uses
  - Command: sysperf-recorder test base_load — run by the user, with `-n/--name`, `-t/--time`, `-c/--config`
- **Collaborators**
  - configuration — settings
  - device_connection — error and connection type
  - capture_session — records
- **External packages** — `clap`, `thiserror`
- **Decisions**
  - The device connection, clock and output streams a command uses enter through `System` — a test replaces them without patching.
