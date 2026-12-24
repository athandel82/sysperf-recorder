# Example reports

**All data here is synthetic.** No device was recorded, and the processes and their values are invented.

| Folder | Recording |
|---|---|
| [`load/`](load/) | 600 seconds of a running device with 4 cores |
| [`startup/`](startup/) | a device with 4 cores from 14 to 150 seconds after it started |
| [`load-after/`](load-after/) | the run of `load/` with a new build of the device's software, and its [comparison](load-after/comparison.md) with `load/` |

In each folder, `sys*.csv`, `testinfo.yaml` and `test.log` are the recording, the input. `KPI_*.txt`, `CpuLoad2.*`,
`Memory.*`, `report.md` and its charts `report-*.svg` are what `summary` writes from it,
and `comparison.md` is what `compare` writes. The [README](../README.md#result) says what each file holds. In the CSV
files only the columns that `summary` needs, and a few more, are filled with plausible values; the others are empty or 0.

## A comparison

[`load-after/comparison.md`](load-after/comparison.md) is what `compare` writes about `load/` and `load-after/`. Three
things were made worse in `load-after/`, and the file names them:

- `hmi_shell` takes more CPU time and more memory,
- `sensor_hub` keeps growing: a new suspected leak,
- less memory stays available, and the mean CPU load is higher, both as a result.

It also differs from `load/` in ways that are no finding: other process IDs, a little more CPU for `media_server` and
`netlinkd`, a little more memory for `nav_engine` and `journald`, and a little more swap. `media_server` and `nav_engine`
leak in both recordings and grow no faster, so their leaks are not worse.

The outputs are made again with these commands, run in the folder of the repository:

```sh
for r in examples/load examples/startup examples/load-after; do cargo run --release -- summary "$r"; done
cargo run --release -- compare examples/load examples/load-after
```

A test compares the text outputs (`report.md` and the SVG charts among them) and the names of all files, not the PNG
pictures: after a change of the drawing of a plot, run the command to renew them.
