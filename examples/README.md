# Example reports

**All data here is synthetic.** No device was recorded, and the processes and their values are invented.

| Folder | Recording |
|---|---|
| [`short/`](short/report.md) | `test short`: 40 seconds of a quiet device with 4 cores |
| [`top_compare/`](top_compare/report.md) | `test top_compare -t 60`: a load peak, with the output of the device's `top` |
| [`fsread_stress/`](fsread_stress/report.md) | `test fsread_stress -t 60 --file /data/video.bin`: the device reads a file from its storage again and again |
| [`load/`](load/report.md) | `test base_load -t 600`: ten minutes of a running device with 4 cores |
| [`startup/`](startup/report.md) | `test startup -t 136`: a device with 4 cores from 13 to 149 seconds after it started |
| [`load-after/`](load-after/report.md) | the run of `load/` a day later, with a new build of the device's software, and its [comparison](load-after/comparison.md) with `load/` |

In each folder, `sys*.csv`, `testinfo.yaml` and `test.log` are the recording, the input. `KPI_*.txt`, `CpuLoad2.*`,
`Memory.*`, `report.md` and its charts `report-*.svg` are what `summary` writes from it, `top.txt` is what `top` printed
on the device, and `comparison.md` is what `compare` writes. The [README](../README.md#result) says what each file holds.

## What to look at

- [`load/`](load/report.md): two programs leak. `media_server` and `nav_engine` grow steadily, the CPU load is high
  between seconds 250 and 385, and meanwhile a part of their heaps goes to swap. Memory is not short then: at least 79 %
  stays available, so the report says to check the swappiness. Every column that can have a value on such a device has
  one, so this is the example to look up a column or a file in.
- [`load-after/comparison.md`](load-after/comparison.md): what a new build made worse, see
  [below](#a-comparison).
- [`startup/`](startup/report.md): the programs start one after the other, each busy at first and reaching its memory
  within 20 seconds; the report says when the load settled and which program started last. The program reads the memory
  of the single processes only at the end of such a recording, because reading it would slow the startup.
- [`short/`](short/report.md): what a healthy device looks like. The report also says what it could not check: 40
  seconds hold too few process samples to suspect a leak.
- [`top_compare/`](top_compare/report.md): `hmi_shell` peaks, and `top` catches a program that no process sample holds.
  In the section `top` of the report, the row without a name, with the ID 1380, is `thumbnailer`: it ran for 6 seconds
  between two process samples. Its name is in [`top.txt`](top_compare/top.txt); the report leaves command names of `top`
  out.
- [`fsread_stress/`](fsread_stress/report.md): the CPU waits for the disk about 21 % of the time, which
  [`CpuLoad2.png`](fsread_stress/CpuLoad2.png) shows as `IOWait`, and `majflt` in `sysProc.csv` grows, as the programs
  load their pages again. The reader is the recorder's own `dd` on the device. No process row shows it: reads and
  samples take turns, so no `dd` runs while the processes are listed.

There is no example of a recording with `--dlt`.

## How they are made

All folders are whole recordings: the program records a device that is scripted in
[`tests/support/example_stories.rs`](../tests/support/example_stories.rs), with a clock that takes no real time, so
every run writes the same bytes. `load-after/comparison.md` is what `compare` writes about `load/` and `load-after/`. A
test compares every file, pictures included. One command renews the folders:

```sh
RENEW_EXAMPLES=1 cargo test --test examples_system
```

It replaces the folders and then fails on purpose: run `cargo test` again without the variable. Renew after an intended
change of an output, of the script, of the program's version (`test.log` holds it) or of the crates that draw the
pictures, and look at the difference before you commit it.

## Columns without values

A column listed here is empty or 0 in every row of every example, because a recording of such a device cannot give it a
value. Every other column of the CSV files, `KPI_*.txt`, `CpuLoad2.txt` and `Memory.txt` has a value somewhere. The
empty name after the last `;` of a CSV header is no column.

| File | Columns | Why |
|---|---|---|
| `sysStat.csv` | `steal`, `guest`, `guest_nice` | only with virtual machines |
| `CpuLoad2.txt` | `Steal_pct` | as `steal` |
| `sysMem.csv` | `Unknown_1` to `Unknown_20` | the program never fills them |
| `sysMem.csv` | `NFS_Unstable`, `Bounce`, `WritebackTmp`, `VmallocChunk` | 0 on a kernel as new as the scripted one, or without such storage |
| `sysProc.csv` | `itrealvalue`, `nswap`, `cnswap` | the kernel always writes 0 |
| `sysProc.csv` | `kstkesp`, `kstkeip` | 0 since Linux 4.9, except on later kernels for a process that is dumping core (seen in 4.14) or ending (seen in 5.2); older kernels gave the stack and instruction addresses to a reader that may trace the process |
| `sysProc.csv` | `signal`, `exit_code` | 0 while a process runs normally |
| `sysProc.csv` | `delayacct_blkio_ticks` | only with delay accounting switched on |
| `sysProc.csv` | `guest_time`, `cguest_time` | only with virtual machines |
| `sysSmaps.csv` | `ShmemHugePages` | the kernel has no such field in `smaps`, only in `/proc/meminfo` |
| `sysSmaps.csv` | `ShmemPmdMapped`, `Shared_Hugetlb`, `Private_Hugetlb` | no shared or reserved huge pages in use |

## Where `NaN` stands

`NaN` means that there is no value to calculate from. In the examples it stands in two places only:

| File | Where | Why |
|---|---|---|
| `CpuLoad2.txt` | the first row | a load is the difference to the sample before, and the first has none |
| `startup/KPI_MemoryTop_*.txt` | the columns `..._End` and `..._Delta` | a startup recording reads the memory of the processes once, at its end. That only snapshot stands in the `..._Start` columns, so there is nothing to subtract. [`load/`](load/) has two snapshots and all values |

## A comparison

[`load-after/comparison.md`](load-after/comparison.md) is what `compare` writes about `load/` and `load-after/`. Three
things were made worse in `load-after/`, and the file names them:

- `hmi_shell` takes more CPU time and more memory,
- `sensor_hub` keeps growing: a new suspected leak,
- less memory stays available, and the mean CPU load is higher, both as a result.

It also differs from `load/` in ways that are no finding: other process IDs, a little more CPU for `media_server` and
`netlinkd`, a little more memory for `nav_engine` and `journald`, and a little more swap. `media_server` and `nav_engine`
leak in both recordings and grow no faster, so their leaks are not worse.
