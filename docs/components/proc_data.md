# proc_data

- **Responsibility** — Turns `/proc` text into values and calculates from them.
- **Purpose** — Calculation can be tested without a device.
- **Interface**
  - Type: CpuSample — parse a CPU sample and take the idle share
  - Error: ProcDataError — defect type none; raised when the text is no sample
- **Collaborators** — none
- **External packages** — `thiserror`
- **Decisions**
  - Domain only: no input or output.
