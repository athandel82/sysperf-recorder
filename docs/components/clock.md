# clock

- **Responsibility** — Tells the date and the monotonic time, and waits; an interrupt signal ends a wait.
- **Purpose** — Tests need no real time.
- **Interface**
  - Port: Clock — local time, monotonic time and waiting; a test fakes it
  - Adapter: SystemClock — the clock of the machine the program runs on
- **Collaborators**
  - interrupt — ends a wait early
- **External packages** — `jiff`
- **Decisions**
  - Adapter only — it has no rule to decide; the port lets tests replace the machine's clock.
