# configuration

- **Responsibility** — Reads and checks the configuration file, with the SSH and ADB settings, the report limits and the comparison limits.
- **Purpose** — Rejects a wrong setting before anything is recorded.
- **Interface**
  - Type: Configuration, Host — the settings; `Configuration::load` reads them
  - Type: SshHost, Password — where an SSH device is and how to log in
  - Type: AdbHost — which ADB device
  - Type: Limits — the report limits
  - Type: ComparisonLimits — the comparison limits
  - Error: ConfigurationError — configuration error; raised when the file is missing or invalid
  - Setting: host.connection, host.name, host.port, host.username, host.password, host.accept_new_host_key, host.serial, host.reconnect, result_dir, limits.*, comparison.* — the keys of the configuration file
- **Collaborators** — none
- **External packages** — `serde`, `serde-saphyr`, `thiserror`
- **Decisions**
  - Error texts never show lines of the file (`without_snippet()`), only the faulty key or value — the file can hold a password.
  - `Password` prints `***` in debug output and has no other text form — it cannot leak through a derived format. The text form of `Host`
    (`this machine`, `<user>@<address>` or `adb device <serial>`) does not print it, since it reaches `test.log`.
