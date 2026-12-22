# interrupt

- **Responsibility** — Notices the signals that ask the program to end, and waits so that they end the wait. Does not decide what ends.
- **Purpose** — One answer to "shall the program end?" for every wait.
- **Interface**
  - Entry: Interrupt — `on_signals` handles SIGINT, SIGTERM and SIGHUP from then on; `check` and `sleep` fail once one has arrived;
    `trigger` stands in for a signal in a test
  - Error: Interrupted — defect type none (the user's wish); names the signal; raised by check and sleep
- **Collaborators** — none
- **External packages** — `signal-hook`, `thiserror`
- **Decisions**
  - A signal that is ignored when the program starts stays ignored — a recording started with `nohup` survives the end of the terminal.
  - Waits look for a signal every 50 ms — one way for blocking and async waits, without a further thread.
