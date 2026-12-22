# capture_session

- **Responsibility** — Creates the result directory, takes samples on time, writes the CSV files.
- **Purpose** — Keeps names, columns and timing of a recording in one place.
- **Interface**
  - Entry: CaptureSession — create a recording and record into it
  - Port: Clock — local time, monotonic time and waiting; a test fakes it
  - Adapter: SystemClock — the real clock
  - Error: CaptureError — defect type none (invalid name, file, connection or sample failure); raised by create and record_cyclic
- **Collaborators**
  - device_connection — runs the sample command
  - proc_data — reads its output
- **External packages** — `jiff`, `thiserror`
- **Decisions**
  - Service layer over the pure `proc_data`. Rows are flushed one by one — a crash loses at most one sample.
