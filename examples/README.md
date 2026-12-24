# Example reports

**All data here is synthetic.** No device was recorded, and the processes and their values are invented.

| Folder | Recording |
|---|---|
| [`short/`](short/report.md) | `test short`: 40 seconds of a quiet device with 4 cores |
| [`top_compare/`](top_compare/report.md) | `test top_compare -t 60`: a load peak, with the output of the device's `top` |
| [`fsread_stress/`](fsread_stress/report.md) | `test fsread_stress -t 60 --file /data/video.bin`: the device reads a file from its storage again and again |
| [`load/`](load/) | 600 seconds of a running device with 4 cores |
| [`startup/`](startup/) | a device with 4 cores from 14 to 150 seconds after it started |
| [`load-after/`](load-after/) | the run of `load/` with a new build of the device's software, and its [comparison](load-after/comparison.md) with `load/` |

In each folder, `sys*.csv`, `testinfo.yaml` and `test.log` are the recording, the input. `KPI_*.txt`, `CpuLoad2.*`,
`Memory.*`, `report.md` and its charts `report-*.svg` are what `summary` writes from it, `top.txt` is what `top` printed
on the device, and `comparison.md` is what `compare` writes. The [README](../README.md#result) says what each file holds.

## What to look at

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

`short/`, `top_compare/` and `fsread_stress/` are whole recordings: the program records a device that is scripted in
[`tests/support/example_stories.rs`](../tests/support/example_stories.rs), with a clock that takes no real time, so
every run writes the same bytes. A test compares every file, pictures included. One command renews the three folders:

```sh
RENEW_EXAMPLES=1 cargo test --test examples_system
```

It replaces the folders and then fails on purpose: run `cargo test` again without the variable. Renew after an intended
change of an output, of the script, of the program's version (`test.log` holds it) or of the crates that draw the
pictures, and look at the difference before you commit it.

`load/`, `startup/` and `load-after/` are different: their recordings are written by hand, and in their CSV files only
the columns that `summary` needs, and a few more, are filled with plausible values; the others are empty or 0. What
`summary` and `compare` write from them is made again with the commands at the end of the next section.

## A comparison

[`load-after/comparison.md`](load-after/comparison.md) is what `compare` writes about `load/` and `load-after/`. Three
things were made worse in `load-after/`, and the file names them:

- `hmi_shell` takes more CPU time and more memory,
- `sensor_hub` keeps growing: a new suspected leak,
- less memory stays available, and the mean CPU load is higher, both as a result.

It also differs from `load/` in ways that are no finding: other process IDs, a little more CPU for `media_server` and
`netlinkd`, a little more memory for `nav_engine` and `journald`, and a little more swap. `media_server` and `nav_engine`
leak in both recordings and grow no faster, so their leaks are not worse.

The outputs of these three folders are made again with these commands, run in the folder of the repository:

```sh
for r in examples/load examples/startup examples/load-after; do cargo run --release -- summary "$r"; done
cargo run --release -- compare examples/load examples/load-after
```

A test compares the names and the content of all files, pictures included: after a change of an output, run these
commands to renew them.
