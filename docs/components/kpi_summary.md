# kpi_summary

- **Responsibility** — Reads the files of a recording, calculates the KPIs, judges them by limits, draws the plots and the charts of the report and writes all with that report. Compares two recordings. Records nothing and needs no device.
- **Purpose** — One place for the meaning of every KPI.
- **Interface**
  - Entry: summarise — write the KPI files and the report of a result directory, judged by the given limits; get their paths and notes for the reader
  - Entry: compare — write what got worse in a result directory against another one, judged by the given limits; get its path and the outcome
  - Type: Summary — the paths of the files written and the notes about them
  - Error: SummaryError — defect type none; raised when the directory holds no recording of this program, a CSV file cannot be read, no CSV file holds a sample, a plot cannot be drawn, or a KPI file cannot be written or removed; also raised by `compare`
- **Collaborators**
  - configuration — the report limits and the comparison limits
- **External packages** — `thiserror`, `plotters`, `png`, `serde`, `serde-saphyr`
- **Decisions**
  - Pure calculation (`cpu`, `memory`, `processes`, `startup`, `process_memory`, `timeline`, `courses`, `programs`, `report`) under a service layer that reads and writes.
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
  - The file names, the column names, the first and last line of `test.log` and the failure text of a restart that
    `recorder` writes are repeated here as text, without an import — a result directory is the interface between the
    two; the integration tests summarise what a recording wrote.
  - The report is data first, and a writer lays it out — a further format needs only a writer.
  - Only `svg` knows the SVG format, and it knows nothing of recordings — a chart changes in one place.
  - Text from the device is marked in the report's data and escaped by the writer — a process name must not become markup.
  - A failure text is cut before what it quotes: after the status of a failed command, after `cannot connect` and before
    a `/proc` line that was found — the quoted text can hold passwords, and a report is passed on. `test.log` keeps it.
  - The report shows program names from `sysProc.csv`, never text of the column `COMMAND` of `top` — it can hold
    passwords, and a report is passed on.
  - A comparison reads both recordings anew — KPI files can be missing, or come from another version or other limits.
  - Recordings that differ in more than the device's behaviour are not compared, except for a restart — a reader would
    use the figures, and a crash must not be hidden.
  - What only the report needs never fails a summary: it is missing, and the report says why.
