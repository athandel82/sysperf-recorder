# kpi_summary

- **Responsibility** — Reads the CSV files of a recording, calculates the KPIs, draws the plots and writes both. Records nothing and needs no device.
- **Purpose** — One place for the meaning of every KPI.
- **Interface**
  - Entry: summarise — write the KPI files of a result directory; get their paths and notes for the reader
  - Type: Summary — the paths of the files written and the notes about them
  - Error: SummaryError — defect type none; raised when the directory holds no recording of this program, a CSV file cannot be read, no CSV file holds a sample, a plot cannot be drawn, or a KPI file cannot be written or removed
- **Collaborators** — none
- **External packages** — `thiserror`, `plotters`, `png`
- **Decisions**
  - Pure calculation (`cpu`, `memory`, `processes`, `startup`, `process_memory`, `timeline`) under a service layer that reads and writes.
  - Columns are found by name, and of two columns of one name the last counts — `sysStat.csv` has `idle` twice, the counter is the second.
  - The clock tick of the times in `/proc` is 1/100 s, a constant of the kernel's interface (`USER_HZ`) — nothing has
    to be recorded for it.
  - A process is its ID and start time — the system reuses IDs, and a process can change its name.
  - The startup KPIs go by the uptime, not by the scenario — a recording does not say its scenario, and a machine
    recorded from its start gives the same values.
  - All KPIs are calculated before a file is written or removed — an error leaves no half summary.
  - The font of the plots is embedded — the picture is the same on every host and needs no system library.
  - The text file of a plot holds exactly what the plot shows; only `plot` knows `plotters` and `png`.
  - A CPU load that the counters contradict is reported in a note, not corrected — the files keep the values of
    `idle_proc`, and the kernel version does not tell which source is right.
  - The notes are returned, not printed — only the command line talks to the user.
  - The file names, the column names and the first and last line of `test.log` that `recorder` writes are repeated
    here as text, without an import — a result directory is the interface between the two; the integration tests summarise
    what a recording wrote.
