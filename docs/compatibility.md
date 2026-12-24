# Compatibility with Linux 3.x to 6.x

What the program reads from a device or runs on it: the form of each item in Linux 3.x to 6.x, what happens when a part
is missing or unknown, and where that is known from. Nothing here was checked on real devices of these kernels.

A form is told by its fields, never by the version number: vendor kernels carry backports.

## How it was found

- **Read:** kernel sources `fs/proc/{uptime,stat,meminfo,array,task_mmu,base}.c` at version tags from v3.0 to v6.12, not
  every file of each tag; `meminfo.c` also at v6.13 to v6.18, `uptime.c`, `stat.c`, `array.c` and `task_mmu.c` also at
  v6.18; and `procps/top.c` of BusyBox 1.19.0, 1.22.0, 1.31.0 and 1.36.1. "From" a version means the first tag read that
  has the form; not every tag between was read.
- **Tried:** with BusyBox 1.36.1, the commands of the CPU, memory, process and process memory samples, of `/etc/issue`
  and `top` (not `reboot`, `sync`, `tee` and `dd`); `top` of procps 4.0.2; and logins to Dropbear servers. All on a
  kernel newer than those of this table.
- **Samples:** `tests/samples/` holds files of 3.0, 3.10, 4.4, 5.10 and 6.12, written by hand from the sources, not taken
  from devices, and `linux-7.0-container`, collected with `tools/collect-sample.sh` in a container on a 7.0 kernel, which
  stands for none of these kernels. The test `compat_system` records and summarises them.
- **A further sample:** collect it as the [README](../README.md#sending-a-sample-of-a-device) says, read it, and put the
  folder into `tests/samples/` under a name of its own; the test takes it without a code change.

## Files of the kernel

| Item (command) | 3.x | 4.x | 5.x | 6.x | Missing or unknown: what the program does | Source |
|---|---|---|---|---|---|---|
| `/proc/uptime` (`cat`) | two numbers; idle time late with `NO_HZ` | same | late: mainline before 5.16; stable has the fix from 5.15.3 and by 5.10.80, 5.4.y (seen in 5.4.250) and older do not | right | not two numbers: error, the recording ends. Late: `idle_proc` and `CpuLoad.mean`, `.min`, `.max` are wrong; use `CpuLoad2.mean`. A note says so when `/proc/uptime` and the counters differ by more than 10 percentage points; they can also differ because they split disk wait differently | `fs/proc/uptime.c`, read |
| `cpu` lines of `/proc/stat` (`grep`) | 10 counters; before 3.2 `idle` is late too, so neither source is right in a single row (`CpuLoad2.mean` is better over a long phase) | 10 | 10 | 10 | fewer than 4 counters or no `cpu<N>` line: error; 4 to 9: empty fields; more: ignored; a counter that falls counts 0 | `fs/proc/stat.c`, read |
| `/proc/meminfo` (`cat`) | `MemAvailable` from 3.14; `VmallocChunk` has a value | `VmallocUsed` is 0 (seen in 4.4 and 4.19); `ShmemHugePages` 4.8, `Percpu` 4.19; `VmallocChunk` has a value up to 4.3, always 0 from 4.4 | `VmallocUsed` real again (seen in 5.4); `KReclaimable`, `FileHugePages` 5.4; `Zswap` 5.19; `NFS_Unstable` is counted up to 5.7, always 0 from 5.8 | `SecPageTables` 6.1, `Unaccepted` 6.6; `Bounce` is counted up to 6.15, always 0 from 6.16; `WritebackTmp` is counted up to 6.16, always 0 from 6.17 | column without field: empty; field without column: not recorded; no `MemAvailable`: the KPI files estimate it; no `MemTotal`, or a value that is no number: error | `fs/proc/meminfo.c`, read |
| `/proc/[pid]/stat` (`cat`) | 44 fields, 47 from 3.3, 52 from 3.5; `wchan` an address | `wchan` 0 or 1 (seen in 4.4); names of kernel workers up to 63 characters from 4.18; `state` is `I` for idle kernel threads (seen in 4.14, not yet in 4.12); `kstkesp` and `kstkeip`: in 3.x and up to 4.8 addresses if the reader may trace the process, else 0; in 4.9 always 0; later 0 except for a process that is dumping core (seen in 4.14) or ending (seen in 5.2) | 52 | 52 | missing fields: empty; fewer than 24: the line is counted as not understood; a line break in a name: its lines are counted as not understood; no line understood: error | `fs/proc/array.c`, read |
| `/proc/[pid]/smaps` (`cat`, `read`) | `VmFlags` from 3.8; `Nonlinear` 3.5 to 3.18; `[stack:<tid>]` from 3.4 | `[stack:<tid>]` to 4.4; `SwapPss` 4.3, `Shared_Hugetlb` 4.4, `ProtectionKey` 4.6, `ShmemPmdMapped` 4.8, `LazyFree` 4.12 | `KernelPageSize` before `Rss` (seen in 4.19); `THPeligible`, `FilePmdMapped` 5.4; `[anon:<name>]` 5.17 | `Pss_Dirty` 6.0, `[anon_shmem:<name>]` 6.2, `KSM` 6.6 | fields are found by name; one without a column is not recorded; a line without `kB` is skipped; no file (`CONFIG_PROC_PAGE_MONITOR` off) or no right: the process is counted as not readable; an ended process has no row | `fs/proc/task_mmu.c`, `base.c`, read |

Memory of thread stacks (`[stack:<tid>]`, 3.4 to 4.4) and of named anonymous memory (`[anon:<name>]`,
`[anon_shmem:<name>]`) has rows of its own in `sysSmaps.csv`. It counts in `KPI_MemoryTop_Total.txt`, not in
`KPI_MemoryTop_AnonTotal.txt` or `KPI_MemoryTop_AnonDelta.txt`.

The report takes the size of a page, in which `rss` is counted, from `KernelPageSize` of `smaps` (the smallest). Where
no memory of a process was read, it has no process memory and says why.

## Commands, tools and connections

The same for all kernels.

| Item | What is needed | Missing or unknown: what the program does | Source |
|---|---|---|---|
| `/etc/issue` (`cat`) | its first word is `baseline` in `testinfo.yaml` | missing, not readable or empty: `unknown` | this program |
| `sh` | `for`, `case`, `if`, `&&`, `\|\|`, `{ }`, pipes, redirections, patterns such as `[0-9]*`, `$?`, `read -r`, `[ -e ]`, `[ -r ]`, `[ -eq ]`; over ADB also a subshell | a command that fails ends the recording | tried with BusyBox 1.36.1, except pipes and the subshell |
| `cat`, `grep`, `echo` | BusyBox 1.36.1 prints the same as the full tools | a command that fails ends the recording | tried with BusyBox 1.36.1 |
| `true`, only over ADB, when connecting and when connecting again | exit status 0, any output | it fails or gives no answer in time: when connecting, the program ends with that error and records nothing; when connecting again, it goes on trying until its time limit for a lost connection | this program |
| `top -b -n 2 -d 3`, only for `top_compare` | any output; it is kept as text in `top.txt`. The report takes from the second list of an output the idle share of the CPU line and, of each process, `PID`, `%CPU` and `%MEM` or `%VSZ`; without `%CPU` or with text it does not understand it says why it shows nothing. procps starts its CPU line with `%Cpu(s):`. BusyBox prints `CPU: … idle`, whole command lines, the columns `CPU` and `%CPU` only when built in, and `%CPU` as a share of all cores | no `top`, or one without `-b`: `top_compare` ends with the error | BusyBox `procps/top.c`, read; BusyBox 1.36.1 and procps 4.0.2 tried |
| `reboot`, only for `startup` | the right to restart, usually root | the recording fails, see the [README](../README.md#recording-the-startup) | this program |
| `sync`, `tee /proc/sys/vm/drop_caches`, `dd bs=1048576`, only for `fsread_stress` | root | the recording fails | this program |
| ADB: the line `=== exit <n>` | the exit status of each command, printed by the device's shell | without it the command counts as failed | this program |
| SSH server | algorithms of the [README](../README.md#ssh). Logins to Dropbear 2019.78 and 2022.83 with an RSA key were reached; no recording was made over them. Dropbear enables SHA-2 message authentication by default from 2015.67 | Dropbear 2014.63 cannot be reached: it offers no SHA-2 message authentication | change log of Dropbear, read; else tried, no login completed |
| `/proc` mounted with `hidepid` | | only the processes of the user are listed, without a sign | manual page proc(5) |
| DLT daemon (`dlt-receive` on the host, `--dlt`) | not examined: its compatibility is not part of this table | see the [README](../README.md#dlt-messages) | none |
