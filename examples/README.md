# Example reports

**All data here is synthetic.** No device was recorded, and the processes and their values are invented.

| Folder | Recording |
|---|---|
| [`load/`](load/) | 600 seconds of a running device with 4 cores |
| [`startup/`](startup/) | a device with 4 cores from 14 to 150 seconds after it started |

In each folder, `sys*.csv`, `testinfo.yaml` and `test.log` are the recording, the input. `KPI_*.txt`, `CpuLoad2.*`,
`Memory.*`, `report.md` and its charts `report-*.svg` are what `summary` writes from it. The [README](../README.md#result) says what each file holds. In the CSV
files only the columns that `summary` needs, and a few more, are filled with plausible values; the others are empty or 0.

The outputs are made again with this command, run in the folder of the repository:

```sh
for r in examples/load examples/startup; do cargo run --release -- summary "$r"; done
```

A test compares the text outputs (`report.md` and the SVG charts among them) and the names of all files, not the PNG
pictures: after a change of the drawing of a plot, run the command to renew them.
