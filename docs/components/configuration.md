# configuration

- **Responsibility** — Reads and checks the configuration file, with the SSH settings.
- **Purpose** — Rejects a wrong setting before anything is recorded.
- **Interface**
  - Type: Configuration, Host — the settings; `Configuration::load` reads them
  - Type: SshHost, Password — where an SSH device is and how to log in
  - Error: ConfigurationError — configuration error; raised when the file is missing or invalid
  - Setting: host.connection, host.name, host.port, host.username, host.password, host.accept_new_host_key, result_dir — the keys of the configuration file
- **Collaborators** — none
- **External packages** — `serde`, `serde-saphyr`, `thiserror`
- **Decisions**
  - Error texts never show lines of the file (`without_snippet()`), only the faulty key or value — the file can hold a password.
  - `Password` prints `***` in debug output and has no other text form — it cannot leak through a derived format. The text form of `Host`
    (`this machine` or `<user>@<address>`) does not print it, since it reaches `test.log`.
