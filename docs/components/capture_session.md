# capture_session

- **Responsibility** — Creates the result directory, takes samples on time, writes the CSV files, the description and the log of a recording.
- **Purpose** — Keeps names, columns and timing of a recording in one place.
- **Interface**
  - Entry: CaptureSession — create a recording and record into it
  - Port: Clock — local time, monotonic time and waiting; a test fakes it
  - Adapter: SystemClock — the real clock
  - Error: CaptureError — defect type none (invalid name, file, connection or sample failure); raised by create, mark, record_test_info, record_cyclic and close
  - Warning: `Samples skipped, the device answered too late: <n> (<files>)` — logged to `test.log` after a sample that made sampling times pass
- **Collaborators**
  - device_connection — runs the sample command and reads `/etc/issue`
  - proc_data — reads its output
- **External packages** — `jiff`, `serde`, `serde-saphyr`, `thiserror`
- **Decisions**
  - Service layer over the pure `proc_data`. Rows are flushed one by one — a crash loses at most one sample.
  - `test.log` is a result file written by the session, not the program's logging — several recordings can run in one
    process, and no library can write into it.
