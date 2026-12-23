# capture_session

- **Responsibility** — Creates the result directory, takes samples on time, writes the CSV files, the description and the log of a recording.
- **Purpose** — Keeps names, columns and timing of a recording in one place.
- **Interface**
  - Entry: CaptureSession — create a recording and record into it: `record_cyclic` for the recording time,
    `record_snapshot` for one process sample and, unless excluded, one process memory sample with the current marker
  - Port: Clock — local time, monotonic time and waiting, which ends early on an interrupt signal; a test fakes it
  - Adapter: SystemClock — the real clock
  - Error: CaptureError — defect type none (invalid name, file, connection or sample failure, interrupt signal, missing result file); raised by create, mark, record_test_info, record_cyclic, record_snapshot and close
  - Warning: `Samples skipped, the device answered too late: <n> (<files>)` — logged to `test.log` after a sample that made sampling times pass
  - Warning: `Process lines not understood: <n>` — logged to `test.log` after a process sample with such lines
  - Warning: `Process memory not readable: <n> of <m> processes` — logged to `test.log` after a process memory sample with such processes
- **Collaborators**
  - device_connection — runs the sample, process and process memory commands and reads `/etc/issue`
  - proc_data — reads its output
  - interrupt — ends a recording early
- **External packages** — `jiff`, `serde`, `serde-saphyr`, `thiserror`
- **Decisions**
  - One loop serves all samples of a recording — the connection interface runs one command at a time, and there is
    no shared state.
  - Service layer over the pure `proc_data`. Rows are flushed one by one — a crash loses at most one sample.
  - Process memory is read in groups of 20 processes — one answer for a large device would be too long and too big.
  - `test.log` is a result file written by the session, not the program's logging — several recordings can run in one
    process, and no library can write into it.
  - A failed write cuts the CSV file back to the end of the write before — a reader would take half a row for values.
    The rows of one process in `sysSmaps.csv` are one write — the sum over a part of them would be taken for its memory.
