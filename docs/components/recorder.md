# recorder

- **Responsibility** — Creates the result directory, takes samples on time, runs the activity of a scenario between the samples, writes the CSV files, `top.txt`, the description and the log of a recording, has the DLT file written, and goes on after a lost connection.
- **Purpose** — Keeps names, columns and timing of a recording in one place.
- **Interface**
  - Entry: Recorder — create a recording and record into it: `record_cyclic` for the recording time with its activity,
    `record_snapshot` for one process sample and, unless excluded, one process memory sample with the current marker; `receive_dlt` to receive the DLT messages until `close`
  - Type: Activity — what runs on the device between the samples: nothing, reads of a file, or `top`
  - Entry: check_target — check the recording name and that a directory with a name of that length can be created in the parent of the result directories, before a recording
  - Error: RecorderError — defect type none (invalid name, file, connection or sample failure, interrupt signal, missing result file, a device that stays away after a lost connection or has restarted meanwhile); raised by create, mark, record_test_info, record_cyclic, record_snapshot, close and check_target
  - Warning: `Samples skipped, their time had passed: <n> (<files>)` — logged to `test.log` after a sample, or after an activity, that made sampling times pass
  - Warning: `Connection lost, connecting again: <cause>` — logged to `test.log` with the time of the loss
  - Warning: `Connected again after <n> s` — logged to `test.log` when the device answers again
  - Warning: `Process lines not understood: <n>` — logged to `test.log` after a process sample with such lines
  - Warning: `Process memory not readable: <n> of <m> processes` — logged to `test.log` after a process memory sample with such processes
- **Collaborators**
  - device_connection — connects again after a loss, tells whether the device has restarted, runs the sample, process, process memory and activity commands, reads `/etc/issue` and receives the DLT messages
  - proc_data — reads its output
  - clock — times the samples and names the result directory
  - interrupt — ends a recording early
- **External packages** — `jiff`, `serde`, `serde-saphyr`, `thiserror`
- **Decisions**
  - One loop serves all samples of a recording and its activity — the connection interface runs one command at a
    time, and there is no shared state.
  - Service layer over the pure `proc_data`. Rows are flushed one by one — a crash loses at most one sample.
  - The recorder, not the connection, waits for a lost device — only it can log the gap and knows the last uptime.
  - Process memory is read in groups of 20 processes — one answer for a large device would be too long and too big.
  - `test.log` is a result file written by the recorder, not the program's logging — several recordings can run in one
    process, and no library can write into it.
  - A failed write cuts a CSV file or `top.txt` back to the end of the write before — a reader would take half a row
    for values. The rows of one process in `sysSmaps.csv` are one write — the sum over a part of them would be taken for
    its memory. So are one output of `top` and its heading — a heading alone would look like an empty list.
