# proc_data

- **Responsibility** — Turns `/proc` text into values and calculates from them.
- **Purpose** — Calculation can be tested without a device.
- **Interface**
  - Type: CpuSample — parse a CPU sample and take the idle share
  - Type: MemorySample — parse a memory sample and give a value by the kernel's field name
  - Type: ProcessSample, ProcessStat — parse a process sample and give the fields of each process
  - Type: ProcessMemory, LibraryMemory — parse a process memory sample and give the memory of each process per library
  - Entry: uptime — the uptime of a text that starts with the content of `/proc/uptime`
  - Error: ProcDataError — defect type none; raised when the text is no sample
- **Collaborators** — none
- **External packages** — `thiserror`
- **Decisions**
  - Domain only: no input or output.
