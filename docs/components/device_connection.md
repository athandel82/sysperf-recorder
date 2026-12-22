# device_connection

- **Responsibility** — Runs a command on the device and returns its output; for an SSH device also checks the host key and logs in. Does not know what the command means.
- **Purpose** — The one seam to the device.
- **Interface**
  - Port: DeviceConnection — run a device command; a test fakes it
  - Entry: connect — the connection of a configured host
  - Type: ConnectOptions — where the user's SSH files are, the time limits and the interrupt
  - Error: ConnectionError — defect type none (environment failure); raised when the device cannot be reached, its host key is not trusted, known_hosts is unusable, the login is refused, the connection is lost, a time limit passes, an interrupt signal arrives (over SSH that ends only the wait, the command on the device may go on), or a command cannot be started or does not exit with 0
- **Collaborators**
  - configuration — which device, and how to log in
  - interrupt — ends a wait early
- **External packages** — `russh`, `rustix`, `thiserror`, `tokio`
- **Decisions**
  - Adapter only. The interface is blocking — callers need no async runtime.
  - A host with recorded keys never gets a further one accepted — a key of another algorithm would bypass the check.
  - The async runtime stays inside the SSH adapter — callers remain blocking.
  - A local command runs in a process group of its own — when its time limit passes or an interrupt signal arrives, all it
    started is ended with it; the terminal's signal does not reach the group.
