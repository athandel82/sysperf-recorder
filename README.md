# sysperf-recorder

Records performance data of Linux devices. Successor of the Python tool `perf_capture`, in development.

What works today: the scenarios `base_load`, `short`, `startup`, `top_compare` and `fsread_stress` record the **CPU counters, the
memory, the processes and the memory of each process per library**, of **the machine the program runs on** or of **a
device reached over SSH or ADB**.
For `startup` also the **DLT messages** of the device can be recorded (`--dlt`).
After a successful recording `test` calculates the **CPU load, the memory usage, the process KPIs and the startup KPIs**; the
command `summary` does so for an older recording. Both also draw the CPU load and the memory over time as **plots**, with
their values as text, and write a **report** (`report.md`) that says whether the device is healthy and what to look
at first. The command `compare` says what got worse in a recording against an earlier one.
Nothing of the summary of the Python tool is missing but its DLT files, which hold no data, and a few averages and ranges in the text files of the plots.

[`examples/`](examples/README.md) shows what the reports look like: a recording of every scenario and a comparison of
two, made from synthetic data.

## Get the program

It runs on Linux. There is no package, so build it in a copy of this repository:

```sh
cargo build --release
```

That needs a current stable Rust toolchain ([rustup](https://rustup.rs)) and a C compiler. The program is then
`target/release/sysperf-recorder` and needs no Python. `cargo run --release --` in the examples below builds and starts
it in one step; with the built program write its path instead. What else a feature needs (`adb`, `dlt-receive`) stands
in its section.

## Supported systems

Devices with Linux 3.0 to 6.12, with the full tools or those of BusyBox. This was checked against the kernel sources and
against samples written from them, not on real devices of each of these kernels. [Compatibility](docs/compatibility.md)
lists what the program needs on each and what it does when a part is missing.

### Sending a sample of a device

`tools/collect-sample.sh` saves what the program reads from a device, so that the device can be added to the tests. It
needs `sh`, `sed`, `cat`, `grep`, `mkdir`, `rm`, `uname`, `id`, `sleep` and, if there is one, `top` (BusyBox has them
all), and changes nothing on the device but the new folder it is given. Run it from this repository:

```sh
ssh root@<device> 'sh -s /tmp/sample' < tools/collect-sample.sh
ssh root@<device> 'tar -C /tmp -cf - sample' | tar -xf -
ssh root@<device> 'rm -r /tmp/sample'
```

Run it as `root`, else the memory of other users' processes is missing.

- **Saved:** `uname -srm`; `/etc/issue`; twice, a few seconds apart, `/proc/uptime`, the `cpu` lines of `/proc/stat`,
  `/proc/meminfo` and the `stat` of every process; the first 40 mappings of the `smaps` of 3 processes; the output of
  `top`.
- **Masked before it is saved:** in process names, paths, names of anonymous memory, user names and `/etc/issue`, each
  letter becomes `x` and each digit `0` (`top` keeps digits in process rows). Spaces and punctuation stay.
- **Not saved:** command lines, environment, host name, network addresses.
- **Left in:** the kernel release of `uname -srm`, which can identify a vendor, process numbers, user numbers, sizes,
  times and the length of names.

Read the folder `sample` before you pass it on.

## Use

Write a `config.yaml`:

```yaml
host:
  connection: ssh        # or adb, or local, the machine the program runs on
  name: 192.168.0.10
  username: root
  password: secret
result_dir: ./result/
```

For a device reached with `adb`:

```yaml
host:
  connection: adb
  serial: emulator-5554  # only needed when several devices are attached
```

All keys are listed under [Configuration](#configuration).

Record:

```sh
cargo run --release -- test base_load -n IDLE -t 60
```

| Scenario | Recording time without `-t` |
|---|---|
| `base_load` | 360 seconds |
| `short` | 40 seconds |
| `startup` | 360 seconds |
| `top_compare` | 360 seconds |
| `fsread_stress` | 360 seconds |

What a scenario does on the device during the recording time:

| Scenario | On the device |
|---|---|
| `base_load`, `short` | nothing |
| `startup` | nothing; the device is restarted **before** the recording, see [Recording the startup](#recording-the-startup) |
| `top_compare` | runs `top` after each CPU sample and keeps its output in `top.txt` |
| `fsread_stress` | reads the file given with `--file` from its storage, again and again; needs root |

All record in three phases, named in the column `marker`:

1. `Test_Start`: a snapshot before the recording time: one process sample, then the memory of every process
   (not for `startup`).
2. `Test_Main`: the recording time, with CPU and memory samples every 4 seconds and process samples after 10 seconds
   and then every 20.
3. `Test_End`: a snapshot after the recording time.

Samples and the work of a scenario run one after the other. A slow one delays the next sample, and sampling times that
pass meanwhile are skipped and counted in `test.log` (`Samples skipped, their time had passed: <n> (<files>)`). After a
failure there is no `Test_End`. A command that runs past the end of the recording time is waited for.

Reading the memory of all processes takes as long as the device needs to print it, 20 processes per command, so a
snapshot can take long. If it takes too long, or a command passes its time limit of 30 seconds, leave the
process memory out with `--no-memory`.

When the connection to an SSH or ADB device is lost during a recording, the program tries to connect again: at once and
then 5 seconds after each failed attempt, for up to 300 seconds. When the device answers, the command is repeated, the
recording goes on and `test.log` states the gap; sampling times that passed are skipped as after a slow sample, and the
exit status is 0 as without a gap. The recording ends as failed, with the rows written so far, when the device stays away
for 300 seconds (an attempt that is running then is waited for), when it has restarted meanwhile, because its counters
start again, or when its host key is not trusted. After a gap, an output of `top` and the process memory of a snapshot can
be younger than the time in their rows, which is that of their sample. With `host.reconnect: false` a lost connection ends
the recording at once.

With `--dlt` the DLT connection is not part of this: when it is lost too, the recording can still fail, over ADB because
the port forwarding is not set up again, and after a gap `Startup_Log.dlt` can miss messages.

To stop a recording early, press Ctrl-C, send SIGTERM or close the terminal (SIGHUP). The recording then ends as failed:
the error names the signal, `test.log` says so, the path of the result directory is printed, the exit status is 1 and
the rows written stay. A signal that the program was started to ignore stays ignored, so a recording started with
`nohup` goes on when the terminal is closed. Over SSH the program stops waiting and closes the connection, over ADB it
ends `adb`; a command that is running on the device may go on. Ctrl-\ ends the program at once: nothing is logged and a
local command may keep running. In a shell loop add `|| break` after the command, so that Ctrl-C ends the loop too.

| Option | Meaning | Default |
|---|---|---|
| `-n`, `--name` | recording name | the scenario name in capitals |
| `-t`, `--time` | recording time in seconds, at least 1 | 360, for `short` 40 |
| `-c`, `--config` | configuration file | `config.yaml` in the current directory |
| `--no-memory` | do not record the memory of the single processes | it is recorded |
| `-f`, `--file` | path on the device of the file that `fsread_stress` reads; mandatory for it, refused for other scenarios | none |
| `--dlt` | record the [DLT messages](#dlt-messages) of the device; only for `startup` | not recorded |

After a successful recording the [KPI files](#summary) lie beside the CSV files. When they cannot be written, the command
exits with 1; the recording stays.

### Configuration

| Key | For | Meaning | Default |
|---|---|---|---|
| `host.connection` | all | `ssh`, `adb`, or `local`: the machine the program runs on | `ssh` |
| `host.name` | ssh | host name or address | `localhost` |
| `host.port` | ssh | TCP port, 1 to 65535 | `22` |
| `host.username` | ssh | user to log in as | none, mandatory |
| `host.password` | ssh | password; `""` is an empty one, which works only if the SSH server accepts it (OpenSSH: `PermitEmptyPasswords yes`; Dropbear never does). It stands in the file as plain text, so let only yourself read the file | none: only key files are tried |
| `host.accept_new_host_key` | ssh | `true`: accept and record the key of an unknown host, see [SSH](#ssh) | `false` |
| `host.serial` | adb | serial number as `adb devices` prints it, needed when several devices are attached | none: the only device |
| `host.reconnect` | ssh, adb | `true`: after a lost connection connect again for up to 300 seconds and go on with the recording; `false`: end it with an error at once | `true` |
| `result_dir` | all | parent of the result directories, relative to the current directory; created if it is missing | `./result/` |
| `limits.*` | report | the limits of the [report](#report) | see there |
| `comparison.*` | compare | the limits of a [comparison](#comparing-two-recordings) | see there |

A key without a value counts as left out, so `host` without one is an error; so is an empty `host.name`, `host.serial` or
`result_dir` (`""`).

Keys of other connection types may stay in the file; they are not used. The section `host` is mandatory. An unknown key,
a key given twice or an unsupported value ends the program before anything is recorded, with a line that names the file
and the cause.

## Recording the startup

```sh
cargo run --release -- test startup -n BOOT
```

**This restarts the device**: the program runs `reboot` on it, which needs the right to do so, usually root. It checks
the recording name and that it can write to `result_dir` first.

The program then tries every second to connect again. The recording starts as soon as the device answers and its uptime
shows that it has restarted. The seconds before SSH or `adb` answers are in no recording; the column `uptime` of the
first row of `sysStat.csv` shows how many are missing.

The recording fails, without a result directory, when

- the device has not restarted within 300 seconds. The limit is checked between two attempts, so an attempt that is
  running can pass it by its own [time limits](#ssh);
- `reboot` failed, for example for lack of rights, and the device still runs 10 seconds later;
- the host key of the device has changed or is unknown. That ends the wait at once.

The error names the cause. A device that was told to restart may still do so after the program has given up.

With `connection: local` **this machine is not restarted**: the recording starts at once, and a note on standard error
says so. To record the startup of this machine, have it start the program when it boots. An SSH host is always
restarted, even if its `name` (default `localhost`) is this machine.

The snapshot `Test_Start` holds no process memory, because reading it would slow the startup.
The section `Startup` of the [report](#report) says when the load settled and which processes used the CPU time of the
startup; `KPI_StartupTop_60.txt` and `KPI_StartupTop_120.txt` list more of them.
`KPI_CpuLoad.txt`, `KPI_MemoryUsage.txt` and `KPI_ProcTop.txt` mean the same as for the other scenarios; the
`KPI_MemoryTop_*.txt` files have one snapshot, so their `End` and `Delta` are `NaN`. Their `_Start` columns hold that
only snapshot, taken at the end of the recording. [`examples/load`](examples/load/report.md) is an example with two
snapshots and all values.

### DLT messages

```sh
cargo run --release -- test startup --dlt
```

The DLT (Diagnostic Log and Trace) messages of the device go to `Startup_Log.dlt` from the restart to the end of the
recording. This needs the program `dlt-receive` in `PATH` (package `dlt-tools` or `dlt-daemon`, depending on the
distribution) and a DLT daemon on port 3490 of the device. That the program can be run is checked before the restart.

- **SSH:** `dlt-receive` connects straight to port 3490 of `host.name`, not through SSH. The port must be reachable and
  the messages travel unencrypted.
- **ADB:** the program forwards port 3490 of this machine, which must be free, with `adb forward`, and removes the
  forwarding at the end. A forwarding left behind is cleared with `adb forward --remove tcp:3490`.
- **This machine:** `dlt-receive` connects to `localhost`.

While nothing has been received, a `dlt-receive` that has ended is started again. The recording fails when the
connection is lost after a message (it ends there and keeps its rows) and when no message has been received at its end
(the CSV files are complete then). Messages from before the connection are there only as far as the daemon kept them.
When the program itself is killed (SIGKILL, Ctrl-\), `dlt-receive` goes on and has to be ended by hand. The file is not
analysed; open it with a DLT viewer.

## Comparing with `top`

```sh
cargo run --release -- test top_compare -t 60
```

After each CPU sample the device runs `top -b -n 2 -d 3`, which prints two lists of processes, 3 seconds apart. Each
output goes to `top.txt` as the device gave it, after a line `=== <host_time>` with the time of that CPU sample. The
first list covers the time since the device or the process started; compare with the **second** one.

For one output, take 100 − `id` of the `%Cpu(s)` line of its second list, and 100 − `idle_proc` of the **next** row of
`sysStat.csv` after the row with the `host_time` of the heading. For example, with the heading `=== 10:15:30`:

```text
top.txt, second list:   %Cpu(s): 12.0 us,  3.0 sy,  0.0 ni, 84.0 id,  1.0 wa, ...   100 − 84.0 = 16 %
sysStat.csv:            10:15:30;Test_Main;...;83;...
                        10:15:34;Test_Main;...;82;...                              100 − 82   = 18 %
```

Both numbers are the share of all cores that was not idle, waiting for the disk (`wa`) included. They differ a little
because `top` covers only 3 of the 4 seconds between the two rows.

The `top` of BusyBox prints this line as `CPU:  12% usr   3% sys ...  84% idle ...`: take 100 − `idle` of it. Its column
`%CPU` of a process is a share of **all cores**, that of the `top` of procps a share of **one core**. BusyBox also prints
the whole command line of each process, which can hold passwords: look through `top.txt` before you pass it on. On a
kernel before 5.16, `idle_proc` can be wrong (see [Summary](#summary)): compare with `Total_CPU_Load` of the next
row of `CpuLoad2.txt` there.

The [report](#report) of such a recording does this for the busiest output, the one whose second list shows the lowest
idle share. It lists the first 10 processes with their program names from `sysProc.csv`, the CPU and memory use `top`
gives, and the CPU load the recording gives for the same process, and takes the load of the device from the CPU counters.
It leaves out command lines. A process that the process sample at or before the output does not list has `–` as its name.

## Reading from the storage

```sh
cargo run --release -- test fsread_stress --file /data/large.bin
```

Until the next sample is due, the device runs again and again
`sync && echo 1 | tee /proc/sys/vm/drop_caches >/dev/null && dd if=<file> of=/dev/null bs=1048576`. Dropping the page
cache needs **root**; without it the file would come from memory, so the recording fails instead. With
`connection: local` this drops the cache of this machine, which slows it for a moment and harms nothing.

Choose a file that is read in well under 4 seconds. A longer read delays samples or makes them be skipped, and one that
takes more than 30 seconds, the time limit of a command, is tried once more over SSH and ADB (unless `host.reconnect` is
`false`), then ends the recording as failed.

## SSH

**Login:** the password first, then the key files `id_ed25519`, `id_ecdsa` and `id_rsa` in `~/.ssh`. Encrypted key files,
key certificates, an SSH agent and keyboard-interactive login are not supported.

**Host key:** the program connects only to a host whose key is in `~/.ssh/known_hosts`.

- *Unknown host:* the error shows the key's fingerprint. Compare it with the one the device shows
  (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`), then log in once with `ssh`, or set
  `host.accept_new_host_key: true` to have the program record keys of unknown hosts itself.
- *Changed key:* always refused, also with that setting. If the device got a new key, for example after flashing, remove
  the old one with `ssh-keygen -R <name>`, or `ssh-keygen -R '[<name>]:<port>'` for a port other than 22.

`/etc/ssh/ssh_known_hosts` is not read. Lines of `known_hosts` with `@revoked`, `@cert-authority`, the patterns `*`, `?`
and `!`, an upper-case host name, tabs or repeated spaces are not evaluated; while `accept_new_host_key` is set, such a
line is an error for a host without a recorded key.

**Time limits:** 20 seconds for connecting and logging in, 30 seconds for each command on the device. The limit for a
command also holds for a local connection, where the command and the processes it started are then ended. Over SSH a
command that passes its limit during a recording counts as a lost connection: unless `host.reconnect` is `false`, the
program connects again and repeats it once, and a second time over the limit ends the recording.

**Old or restricted devices:** a server that offers only SHA-1 or NIST curve (`ecdh-sha2-nistp*`) key exchange, or only
CBC or AES-128-GCM encryption, cannot be reached, nor one with only SHA-1 or MD5 message authentication, unless it
offers ChaCha20-Poly1305 or AES-256-GCM, which need none.

## ADB

The program runs the `adb` program of the Android platform tools, which must be in `PATH`; `adb` starts its server
itself.

- *Several devices:* without `host.serial`, `adb` refuses to choose and the recording fails with its message.
- *Unauthorised device:* accept the question on the device about USB debugging from this machine, then start again. A
  missing, offline or unauthorised device fails before a result directory is made.
- *Process memory:* reading that of processes of other users needs root, for example after `adb root`.
- *A failed command:* the error gives its exit status and the message of `adb` or of the device's shell or program.
  Where `adb` gives no message, as with old devices, only a last line of the output that starts like such a message,
  such as `top: ...`, is shown; other output can hold passwords. Run the command in `adb shell` to see all of it.

**Time limits:** 20 seconds for the first command, which checks that the device answers, and 30 seconds for each later
one. A command that passes its limit, or is running when a signal arrives, may go on on the device. During a recording
the recorder repeats a command over its limit once, as over [SSH](#ssh), unless `host.reconnect` is `false`.

## Result

Each recording gets the new directory `<result_dir>/<YYYYmmddHHMMSS>_<name>` (local time); its path is printed when
the recording ends, after a failure too. When its CSV files or `test.log` cannot be created, no directory stays. It
holds:

| File | Content |
|---|---|
| `sysStat.csv` | CPU counters, one row every 4 seconds |
| `sysMem.csv` | memory, one row every 4 seconds |
| `sysProc.csv` | processes, one row per process and process sample |
| `sysSmaps.csv` | memory of the processes, one row per process and library in each snapshot (for `startup` only in `Test_End`); only the column names with `--no-memory` |
| `testinfo.yaml` | `baseline` (first word of the device's `/etc/issue`, `unknown` without one), `test_name`, `test_id` (start time) |
| `test.log` | what was recorded, from which device, and how it ended |
| `top.txt` | only for `top_compare`: the output of the device's `top` after each CPU sample |
| `Startup_Log.dlt` | only with `--dlt`: the [DLT messages](#dlt-messages) of the device |
| `report.md`, `report-*.svg` | written with them: the [report](#report) and its charts |
| `KPI_*.txt` | after a successful recording, or written by `summary`: the [KPI files](#summary) |
| `CpuLoad2.png`, `CpuLoad2.txt`, `Memory.png`, `Memory.txt` | written with them: the [plots](#plots) and their values |
| `comparison.md` | written by [`compare`](#comparing-two-recordings) into the directory of the later recording |

In the CSV files fields are separated by `;` (a `;` or control character inside a value is written as `_`), and all start
with these columns:

| Column | Meaning |
|---|---|
| `host_time` | local time `HH:MM:SS` of the sample |
| `marker` | phase of the scenario (`Test_Start`, `Test_Main`, `Test_End`) |
| `uptime`, `idle` (third and fourth column) | seconds since start, and seconds idle summed over all cores (`/proc/uptime`) |
| `idle_proc` | percent of the time the cores were idle since the previous sample in that file; empty in the first sample |

`sysStat.csv` goes on with `user` to `guest_nice`, the counters of the `cpu` line of `/proc/stat` in clock ticks: `user`
programs, `nice` programs of low priority, `system` kernel, `idle` nothing to do, `iowait` waiting for the disk, `irq` and
`softirq` hardware and software interrupts, `steal` taken by other virtual machines, `guest` and `guest_nice` running
virtual machines (contained in `user` and `nice`). See [proc_stat(5)](https://man7.org/linux/man-pages/man5/proc_stat.5.html).

`sysMem.csv` goes on with the values of `/proc/meminfo` in kB, each column holding the field of that name (`MemTotal`,
`MemFree`, `MemAvailable`, ...). `Active_anon`, `Inactive_anon`, `Active_file` and `Inactive_file` are the kernel's
`Active(anon)`, `Inactive(anon)`, `Active(file)` and `Inactive(file)`. `Unknown_1` to `Unknown_20` are always empty.
Kernel fields without a column are not recorded. What the fields mean:
[proc_meminfo(5)](https://man7.org/linux/man-pages/man5/proc_meminfo.5.html).

`sysProc.csv` goes on with the fields of `/proc/[pid]/stat`, in the order and with the names and units of
[proc(5)](https://man7.org/linux/man-pages/man5/proc_pid_stat.5.html): CPU times such as `utime` and `stime` are in clock
ticks, `vsize` is in bytes and `rss` in pages. `comm` is the process name without parentheses. Processes that the
device hides from the user, for example through the mount option `hidepid`, are not listed. A process whose name holds
a line break is left out too; its lines count as not understood in `test.log`.

`sysSmaps.csv` goes on with:

| Column | Meaning |
|---|---|
| `ProcId`, `ProcName` | process ID and name, as in `sysProc.csv`. The name is empty when the process sample listed the ID under two names |
| `Library` | the file name, without directory and without ` (deleted)`, of the mapped file; names of the kernel such as `[heap]`, `[stack]` or `[anon:…]` as they are; `[anonymous]` for memory without a name. Files of one name in different directories share a row |
| `Size` to `Locked` | the fields of that name of [`/proc/[pid]/smaps`](https://man7.org/linux/man-pages/man5/proc_pid_smaps.5.html) in kB, added up over the mappings of the library; `KernelPageSize` and `MMUPageSize` hold the largest value |
| `Total` | `Rss` + `Swap`: the memory of the library in use, in RAM or swapped out |

Do not add up `Total` over processes: memory that processes share counts in each of them. `Pss` divides shared memory
among them and can be added up. Kernel threads and zombies have no memory of their own and no row. Reading the memory of
processes of other users needs root; `test.log` says for each snapshot how many processes could not be read
(`Process memory not readable`). The cause is a missing right or, when it is all processes also as root, a kernel built
without `CONFIG_PROC_PAGE_MONITOR`, which has no `smaps`.

A value the kernel does not provide is an empty field.

### `test.log`

Each line is `<YYYY-mm-dd HH:MM:SS> <level> <message>`, the level (`INFO`, `WARNING` or `ERROR`) padded to 8 characters:
the program version, the recording name, the device (`this machine`, `<user>@<address>` for SSH, or `adb device` with
`host.serial` when it is set; the password is never written), each marker, a warning when samples were skipped, process
lines were not understood or the memory of processes could not be read
(`Process memory not readable: <n> of <m> processes`), two warnings for a gap (`Connection lost, connecting again: <cause>`
and `Connected again after <n> s`), and at the end `Recording ended` or `Recording failed: <cause>`;
the cause can be an interrupt signal. A log without either line belongs to an incomplete recording (the program was
ended by force, or the power was lost).

## Summary

```sh
cargo run --release -- summary result/20260102030405_IDLE
```

`test` writes the KPI files itself when the recording has succeeded, for every scenario; it prints only the path of the
result directory. The command `summary` is needed for a failed or incomplete recording, or after the CSV files were
edited. It reads the four CSV files, `test.log` and `testinfo.yaml` of a result directory, needs no device, writes the KPI files into that directory
(replacing older ones) and prints their paths. They are text tables with columns separated by spaces; `NaN` marks a value
that cannot be calculated, such as the CPU load when the only sample of a phase is the first of the recording.
`KPI_CpuLoad.txt` and `KPI_MemoryUsage.txt` have one row for each phase that has samples in the CSV file, so `Test_Start`
and `Test_End` have none, and values with two decimals.

A recording that failed or is incomplete can be summarised; a note on standard error then says so, with the cause of a
failure, and the exit status stays 0. One made with the Python tool cannot (its values are wrong); the first line of
`test.log` tells them apart. A last CSV row without its line break is left out.

A CSV file without a sample (only its column names, or not even a line) costs only the KPI files that need it: the others
are written, and a note names the empty file and what is missing (its plot and values included). When `sysStat.csv`, `sysMem.csv` and `sysProc.csv` are
all without a sample, the summary fails. An empty `sysSmaps.csv` gives no note, since process memory is often left out on
purpose; its rows are not read when `sysProc.csv` holds no sample. A missing CSV file is an error.

A KPI file of an earlier summary that this one does not write is removed, so that old values are not taken for new ones.
Only files with the names of this section are touched. A summary that cannot calculate a value changes nothing.

`KPI_CpuLoad.txt`:

| Column | Meaning |
|---|---|
| `marker` | the phase |
| `CpuLoad.mean` | mean of 100 − `idle_proc` in percent of all cores, weighted by the seconds (`uptime`) of each interval |
| `CpuLoad2.mean` | counter load in percent: share of the ticks of all counters except `guest` and `guest_nice` that were not `idle`, over all intervals together |
| `CpuLoad.min`, `CpuLoad.max` | smallest and largest 100 − `idle_proc` in percent |
| `CpuLoad.len` | number of samples |

An interval is the time between two rows and belongs to the phase it ends in.

Time in which a core waits for the disk counts as load in all these values, because the kernel does not count it as idle.
A high load can therefore mean waiting instead of computing, above all with `fsread_stress`. `IOWait_pct` of
`CpuLoad2.txt` shows how much it was in percent, and the growth of the counter `iowait` in `sysStat.csv` in clock ticks.

**Idle time on older kernels.** A kernel without the fix updates the idle time of `/proc/uptime` late while a core
sleeps: mainline before 5.16; stable kernels have the fix from 5.15.3 and by 5.10.80, 5.4.y (seen in 5.4.250) and older
do not. `idle_proc` and with it `CpuLoad.mean`, `CpuLoad.min` and `CpuLoad.max` can then be wrong. The counters of
`/proc/stat`, and so `CpuLoad2.mean` and `CpuLoad2.txt`, are not affected. The two sources can also split waiting for
the disk differently.

When the two sources differ by more than 10 percentage points in an interval of 1 second or more, `summary` and `test`
print a note on standard error with the largest difference; use `CpuLoad2.mean` then. No note does not prove that
`CpuLoad.*` is exact: on a kernel before 5.16, prefer `CpuLoad2.mean` and `CpuLoad2.txt` anyway. The column `idle_proc`
of `sysMem.csv`, `sysProc.csv` and `sysSmaps.csv` has the same fault. Before 3.2 the counter `idle` is late too, so
single rows of both sources are unreliable; over a long phase `CpuLoad2.mean` is still the better value.

`KPI_MemoryUsage.txt` holds means over the samples of the phase; 1 MB is 1024 kB.

| Column | Meaning |
|---|---|
| `marker` | the phase |
| `MemUsed.mean(%)`, `MemUsed.mean(MB)` | used memory, `MemTotal` − `MemFree`, in percent of the total and in MB |
| `MemReallyUsed.mean(%)`, `MemReallyUsed.mean(MB)` | `MemTotal` − `MemAvailable`: what programs cannot get. A kernel before 3.14 has no `MemAvailable`; then `MemFree` + `Buffers` + `Cached` − `Shmem` counts as available |
| `MemTotal(MB)` | total memory in MB |
| `count` | number of samples |

On an almost empty device really used memory can be slightly above used memory, because the kernel keeps a reserve.

To check a value by hand, take the rows of one phase from the CSV file: `CpuLoad.mean` is the sum of
(100 − `idle_proc`) × (seconds since the previous row) divided by the sum of those seconds; `MemUsed.mean(MB)` is the mean
of (`MemTotal` − `MemFree`) / 1024.

`KPI_ProcTop.txt` lists the 20 processes with the highest process load over the whole recording, the highest first:

| Column | Meaning |
|---|---|
| `PID` | process ID |
| `Command` | the last name of the process; white space is written as `_`, an empty name as `-` |
| `CPU_%` | CPU time used, in percent of one core, as `top` shows it: a process with several busy threads can exceed 100, up to 100 per core |
| `TotalTime_Delta`, `UserTime_Delta`, `SystemTime_Delta` | CPU time in clock ticks of 1/100 s: `utime` + `stime`, `utime`, `stime` |
| `Samples` | number of process samples that list the process |

The values are the differences between the first and the last process sample that list the process, divided by the
seconds (`uptime`) between them. A process is its ID and start time. Processes in one sample only, or without CPU time
between the two, are not listed, so the file can hold only its column names. CPU time used before the first sample of a
process is not counted. To check a value: (`utime` + `stime` of the last row − of the first) / 100 / seconds × 100.

`KPI_StartupTop_60.txt` and `KPI_StartupTop_120.txt` list the 20 processes that used the most CPU time in the first 60 and
in the first 120 seconds after the device started (`uptime` 60.00 or 120.00 included), the highest first, equal ones by ID
and start time:

| Column | Meaning |
|---|---|
| `PID` | process ID |
| `Command` | the last name of the process within the window, written as in `KPI_ProcTop.txt` |
| `Age_Seconds` | age of the process in the first process sample that lists it: its `uptime` − `starttime` / 100 seconds, at least 0 |
| `StartTime_Ticks` | when the process started, in clock ticks of 1/100 s since the device started |
| `CPU_%` | startup load: CPU time from the start of the process, in percent of one core over the time from boot to `Uptime_Seconds`; up to 100 per core |
| `TotalTime_Ticks` | `utime` + `stime` in the last process sample of the window that lists the process, in clock ticks |
| `Uptime_Seconds` | `uptime` in seconds of the last process sample of the window, the same in every row: how far the values reach |

A file is written when the recording holds a process sample in its window, whatever the scenario; else it is neither
written nor printed. A recording that begins long after the device started gets neither. Processes without CPU time are
not listed, so a file can hold only its column names. All processes share the divisor, so one started late in the window
does not lead the list for a short burst. A process that ended within the window is listed with the values of the last
sample that lists it.

To check a value: in `sysProc.csv`, take the last row of the process (`pid` and `starttime`) with an `uptime` within the
window, and the highest `uptime` within the window of any row: (`utime` + `stime`) / 100 / that `uptime` × 100.

The limits: a process that starts and ends between two samples is not seen, and CPU time after the last sample of a process
that ended is missing. Samples come every 20 seconds, so the values can end well before the end of the window;
`Uptime_Seconds` says where. If the device restarts during the recording, the startup files count only the samples before
the restart. `KPI_ProcTop.txt` does not have this rule.

The five `KPI_MemoryTop_*.txt` files compare the first with the last snapshot of the recording (`Test_Start` and
`Test_End`), one row for each process, ordered by ID:

| File | Columns after `ProcId` and `ProcName` | Value |
|---|---|---|
| `KPI_MemoryTop_Total.txt` | `MemTotal_Start`, `MemTotal_End`, `MemTotal_Delta` | `Total` added up over all libraries |
| `KPI_MemoryTop_HeapTotal.txt` | `HeapTotal_Start`, `HeapTotal_End`, `HeapTotal_Delta` | `Total` (`Rss` + `Swap`) of `[heap]` |
| `KPI_MemoryTop_HeapDelta.txt` | `HeapDelta_Start`, `HeapDelta_End`, `HeapDelta_Delta` | `Anonymous` of `[heap]` |
| `KPI_MemoryTop_AnonTotal.txt` | `AnonTotal_Start`, `AnonTotal_End`, `AnonTotal_Delta` | `Total` of `[anonymous]` |
| `KPI_MemoryTop_AnonDelta.txt` | `AnonDelta_Start`, `AnonDelta_End`, `AnonDelta_Delta` | `Anonymous` of `[anonymous]` |

Values are whole kB, and `..._Delta` is end minus start. `HeapDelta` and `AnonDelta` are the Python tool's names: in
them `Delta` does not mean a difference. Their `..._Start` and `..._End` columns hold values of the column `Anonymous`,
and only `..._Delta` is a difference.

- A process that a snapshot does not hold (not yet started, ended or not readable) is `NaN` there and in `Delta`.
- A process whose rows could not all be written to `sysSmaps.csv`, as on a full disk, has none there. A recording
  ended by force or by a power loss while they were written can keep a part of them, and too little memory.
- With one snapshot only, as after a failed recording or for `startup`, `End` and `Delta` are `NaN`. For `startup` the
  `_Start` columns hold that snapshot, although it was taken at the end of the recording;
  [`examples/load`](examples/load/report.md) is an example with all values.
- A process without heap (or anonymous memory) in a snapshot that holds it has 0 there. The heap and anonymous files list
  only processes that have such memory in one of the two snapshots.
- Named anonymous memory, such as Android's `[anon:libc_malloc]` (`[anon:…]`), counts only in `KPI_MemoryTop_Total.txt`,
  and so do the thread stacks that Linux 3.4 to 4.4 names `[stack:<tid>]`: `KPI_MemoryTop_AnonTotal.txt` and
  `KPI_MemoryTop_AnonDelta.txt` are without them.
- An empty `Total` or `Anonymous` of a library makes the value of the process `NaN`.
- With `--no-memory` the five files are not written.

### Report

`report.md` is the file to read first. `test` writes it after a successful recording, judged by the `limits` of its
configuration file. A failed or incomplete recording has no report until you run `summary`, which judges by the default
limits unless you name a configuration file:

```sh
cargo run --release -- summary -c config.yaml result/20260102030405_IDLE
```

It holds, in this order: the verdict, at most 5 findings (the most urgent first, a line gives the number of further
ones), the [charts](#charts-of-the-report), the key figures, what is missing and why, the checks, for a
recording of a startup [how it went](#startup-in-the-report), a table of at most 20 processes by CPU time, a table of
the 20 processes whose memory grew most together with the 10 with the highest peak, each with its peak and when
(processes without memory in RAM, such as kernel threads, are not in it), for `top_compare` the
[busiest output of `top`](#comparing-with-top), the limits used and facts about the recording.

| Verdict | Meaning |
|---|---|
| ✔ Healthy | no limit is exceeded |
| ⚠ Needs attention | a limit is exceeded, or the device restarted during the recording |
| ✖ Unhealthy | available memory fell below the critical limit |
| ? Unclear | no limit is exceeded and no restart is seen, but the recording failed or is incomplete, or CPU load or available memory could not be checked |

Findings are: too little available memory, a restart of the device, a failed or incomplete recording, suspected leaks,
a high CPU load, waiting for the disk, growth of the used swap, and the two processes with the most CPU time. The finding
about memory names up to 3 processes with the most resident memory, from the last process sample at or before the lowest
memory sample that gives it, else from the first one.

The device **restarted during the recording** when the uptime falls in a CSV file, or when the recording failed because
the device had restarted while the connection was lost, which is the usual case over SSH and ADB. Only what came before
counts. The finding gives the time of the last sample before the restart. In the second case it stands for the failure
too, which is not listed again. When a recording failed or is incomplete without such a sign, the check `Restart` says
`not checked`: the device may have restarted unseen.

| Key in `limits` | Default | The check is exceeded when |
|---|---|---|
| `cpu_load_percent`, `cpu_load_seconds` | 80, 30 | the intervals with a load (by the CPU counters) at or above the first add up to at least the second |
| `memory_available_percent` | 20 | available memory is below it at any sample |
| `memory_critical_percent` | 5 | the same; the verdict is then Unhealthy |
| `swap_growth_mb` | 50 | used swap in the last sample is at least this above the first |
| `disk_wait_percent` | 10 | the mean `iowait` is at least this |
| `leak_rising_steps_percent`, `leak_growth_mb`, `leak_growth_mb_per_minute` | 80, 10, 1 | for one process, all three are reached: share of the steps between process samples in which `rss` rises, its growth, and the slope of the least-squares line |

Each value is a number of 0 or more, a percent value at most 100, and `memory_critical_percent` is at most
`memory_available_percent`. The defaults are not yet checked on real devices.

`limits` also holds `settled_load_percent` (default 50), which is no check: a load below it counts as
[settled](#startup-in-the-report).

A part without samples is listed under "Not in this report" with the reason: one process sample gives no process loads,
`--no-memory` gives no process memory (the page size of `rss` comes from it), a suspected leak needs 10 process samples
after the first 120 seconds of uptime, and what came after a restart of the device is not counted. A `top.txt` that is
empty, not understood, or from a BusyBox `top` built without `%CPU` is listed there too. A recording without any sample
has no report.

The report leaves out what follows the status of a failed device command; `test.log` has it. Limits of the data: a long
busy startup can give "Needs attention", and the other findings are no proof of a fault.

#### Startup in the report

A recording whose first sample has an uptime of at most 120 seconds begins with the start of the device. Its **settling
time** is the first uptime from which on the CPU load (by the counters) stays below `settled_load_percent` for at least
30 seconds. An interval of more than 30 seconds proves nothing: its mean can hide a busy time. The sentence beside the
verdict gives the time, and the section `Startup` says

- when the recording began, and one of: settled after that many seconds; settled before the recording began; not settled
  by the end, with the reason;
- whether the load was at or above the limit again later, when first and for how long;
- the 10 processes with the most CPU time in the first 120 seconds of uptime, each with its start time and its CPU time
  up to the last process sample of the first 60 and of the first 120 seconds (one column when there is no earlier
  sample of its own), and which of them started last.

The settling time is a figure, not a check: it changes no verdict. Only samples before a restart of the device count.

#### Charts of the report

`report.md` shows four SVG pictures that lie beside it. Each title says what the chart shows.

| File | Shows |
|---|---|
| `report-cpu-load.svg` | CPU load over time (by the CPU counters), the intervals at or above the limit in red, the highest value |
| `report-memory-available.svg` | available memory over time between 0 and the total, the limit, the lowest value |
| `report-process-cpu.svg` | the 10 processes with the highest mean load as bars, each with its peak; only processes that used CPU time |
| `report-process-memory.svg` | `rss` over time: in colour the two suspected leaks with the highest growth, without a leak the two largest; in grey the others of the 20 largest |

A chart without its samples is not written and is listed under "Not in this report". A line with more than 600 samples is
drawn as 600 groups of neighbours, each with its highest load, lowest available memory or last `rss`. Names in a chart
are cut to 20 characters.

### Plots

`CpuLoad2.png` (1200 × 800 pixels) and `Memory.png` (1200 × 1000) show the CPU load and the memory over the recording,
with a white background and the legend right of the axes. The time axis of both is in seconds since the first sample of
the CSV file; CPU and memory samples exist only in `Test_Main`. The font is part of the program, so a picture looks alike
on every machine.

`CpuLoad2.png` is a **stack** of the CPU shares, from the bottom up system, user, nice, softirq, irq, iowait and steal,
in percent of the CPU time of all cores, by the counters of `sysStat.csv`. The top of the stack is the load; what is above
it is idle time. Read the share of one part as the height of its own colour, not the height of its upper edge. Each
interval between two samples is drawn as wide as the time it covers, so a skipped sample gives a wide step. All seven
names are in the legend, also those without load.

`Memory.png` shows above the total, the used (caches included) and the really used memory, below the total and the used
swap, all in MB of 1024 kB. The lower title says `Swap: none reported` when `SwapTotal` is 0 or missing: a kernel that
lacks the field does not say whether there is swap.

`CpuLoad2.txt` and `Memory.txt` hold exactly the plotted values, one row per sample, as text tables with columns
separated by spaces and values with two decimals:

| Column of `CpuLoad2.txt` | Unit | Meaning |
|---|---|---|
| `Time_seconds` | s | time since the first sample |
| `System_pct`, `User_pct`, `Nice_pct`, `SoftIRQ_pct`, `IRQ_pct`, `IOWait_pct`, `Steal_pct` | % of all cores | share of the CPU time since the previous sample that the counter of that name grew by |
| `Idle_pct` | % of all cores | 100 − `Total_CPU_Load` |
| `Total_CPU_Load` | % of all cores | share of the CPU time that was not `idle` |
| `Uptime_Seconds` | s | `uptime` of the sample, to find the row in the CSV file or the time since boot |

| Column of `Memory.txt` | Unit | Meaning |
|---|---|---|
| `Time_seconds` | s | time since the first sample |
| `MemTotal_MB` | MB | `MemTotal` |
| `MemUsed_MB` | MB | used memory, `MemTotal` − `MemFree` |
| `MemReallyUsed_MB` | MB | really used memory, as in `KPI_MemoryUsage.txt` |
| `MemFree_MB` | MB | `MemFree` |
| `MemReallyAvailable_MB` | MB | total minus really used memory |
| `Buffers_MB`, `Cached_MB` | MB | `Buffers`, `Cached` |
| `SwapTotal_MB`, `SwapFree_MB` | MB | `SwapTotal`, `SwapFree` |
| `SwapUsed_MB` | MB | used swap, `SwapTotal` − `SwapFree` |
| `Uptime_Seconds` | s | `uptime` of the sample |

`NaN` stands in the shares of the first CPU sample, which has no earlier one, where the counters did not grow, and for a
field the kernel lacks. A counter that the kernel sets back a little counts 0; the shares of that row can then add up to
more than 100, and the stack ends at 100. `Total_CPU_Load` is the counter load of one interval: `CpuLoad2.mean` of
`KPI_CpuLoad.txt` is the same share over all intervals of a phase together, so it is the mean of `Total_CPU_Load` weighted
by the CPU time of each interval, not the plain mean of the rows.

With one sample only, both pictures are written: dots in the memory plot, empty axes in the CPU plot and a time axis of
1 second. Without a sample in a CSV file, its plot and values are not written. If the device restarts during the
recording (the uptime falls), the plots and their values end before that, and a note on standard error says so.

## Comparing two recordings

```sh
cargo run --release -- compare result/20260102030405_BUILD_41 result/20260109030405_BUILD_42
```

`compare` takes the result directory of the earlier recording, then that of the later one, and writes `comparison.md`
into the second (replacing an older one). It prints the path of the file and, as a note on standard error, the outcome.
It reads the CSV files, `test.log` and `testinfo.yaml` of both, needs no device and no earlier `summary`, and changes
nothing in the first directory. `summary` neither writes nor removes `comparison.md`. `-c config.yaml` names a
configuration file for the limits; its sections `limits` and `comparison` are used.
[`examples/load-after/comparison.md`](examples/load-after/comparison.md) shows what such a file looks like, made from
synthetic data.

For a pair that can be compared, record the **same scenario** for the **same time** on the **same device**, with the same
options. The program cannot tell `fsread_stress` and `base_load` apart: the file shows both recording names, so give
recordings names that say what they are.

| Outcome | Meaning |
|---|---|
| ⚠ Got worse | a figure got worse beyond its limit, or only the later recording has a restart of the device |
| ? Not comparable | the recordings differ too much; the reasons are listed |
| ? Unclear | nothing is worse, but a recording failed or is incomplete, or CPU load, available memory or all figures of the programs are not known in both |
| ✔ Nothing got worse | no compared figure got worse beyond its limit |

Two recordings cannot be compared when only one begins with the start of the device (its first sample has an uptime of
at most 120 seconds); only one ran `top`; only one holds process memory; the numbers of cores differ; the total memory
differs by more than 5 %; the shorter lasted less than 90 % of the time of the longer; or no figure is known in both.
The number of cores is calculated from the CPU counters, so cores switched on or off count as a difference. A restart
that only the later recording has is named even then, so that a build that crashes the device is not hidden.
For a recording that failed or is incomplete without a sign of a restart, the restart is `not compared`: it may have
happened unseen.

The file holds the verdict, at most 5 findings, a table of the device's figures, the programs by memory and by CPU (all
processes of one name added up, all `kworker/…` as `kworker`; 10 rows, but every one that is worse or was not compared), and the limits used.

Of two recordings of a startup, the figures include the [settling time](#startup-in-the-report). It can be known only as
a range: `at most 14 s` when the load had settled before the recording began, `at least 146 s` when it had not settled
by the end. Samples more than 30 seconds apart leave it open as well: `40 to 80 s` when the load was last seen busy at
40 s, `at most 80 s` when it was never seen busy, `–` when nothing is known. It is worse when the lowest possible later
value is at least `settling_seconds` above the highest possible earlier one, and better the other way round. Else it is
`ok` when both times are exact or both loads had settled before their recordings began, and `not compared` otherwise,
which alone does not make the outcome `Unclear`.

| Key in `comparison` | Default | Worse when |
|---|---|---|
| `available_memory_points` | 5 | the lowest available memory, in percent of the total, fell by at least this |
| `cpu_load_points` | 5 | the mean CPU load, in percent of all cores, rose by at least this |
| `disk_wait_points` | 5 | the mean `iowait`, in percent of all cores, rose by at least this |
| `settling_seconds` | 20 | the settling time of a startup is later by at least this |
| `swap_growth_mb` | 50 | the growth of the used swap, last minus first sample, is higher by at least this |
| `leak_growth_mb` | 10 | a program has a suspected leak only in the later recording, and its growth is higher by at least this; or it has one in both, and its growth is higher by more than this |
| `program_cpu_points` | 10 | the CPU load of a program, in percent of one core, rose by at least this **and** by `program_percent` |
| `program_memory_mb` | 20 | the mean memory of a program rose by at least this **and** by `program_percent` |
| `program_percent` | 20 | the relative part for programs, in percent of the earlier value |

Each value is a number of 0 or more. A change exactly at a limit is worse, except for a suspected leak of both
recordings. The defaults are not yet checked on real
devices. One recording each can differ by chance: record both again before you call a change a regression.

The exit status is 0 whenever the comparison was written, whatever its outcome; a script reads the outcome from the
note or the file.

## Exit status

| Code | Meaning |
|---|---|
| 0 | the command succeeded |
| 1 | it failed, a recording was interrupted, a result file is missing at its end or the summary after a successful recording failed; the cause is one line on standard error, and rows already written are kept |
| 2 | wrong arguments |

## Documentation

- [Example reports](examples/README.md), from synthetic data
- [Differences from the Python tool](docs/python-differences.md)
- [Compatibility with Linux 3.x to 6.x](docs/compatibility.md)
- [Features](docs/features.md)
- [Glossary](docs/glossary.md)

For developers:

- [Architecture](docs/architecture.md), with one card per component
- [Test strategy](docs/test-strategy.md)

## License

MIT, see [LICENSE](LICENSE). The program embeds the font Roboto Regular 2.138 (`assets/Roboto-Regular.ttf`) to draw its
plots; it is under the Apache License 2.0, see [assets/Roboto-LICENSE.txt](assets/Roboto-LICENSE.txt).
