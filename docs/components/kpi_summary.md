# kpi_summary

- **Responsibility** — Reads the CSV files of a recording, calculates the KPIs and writes the KPI files. Records nothing and needs no device.
- **Purpose** — One place for the meaning of every KPI.
- **Interface**
  - Entry: summarise — write the KPI files of a result directory and get their paths
  - Error: SummaryError — defect type none; raised when the directory holds no recording of this program, a CSV file cannot be read or holds no sample, or a KPI file cannot be written
- **Collaborators** — none
- **External packages** — `thiserror`
- **Decisions**
  - Pure calculation (`cpu`, `memory`) under a service layer that reads and writes.
  - Columns are found by name, and of two columns of one name the last counts — `sysStat.csv` has `idle` twice, the counter is the second.
  - All KPIs are calculated before a file is written — an error leaves no half summary.
