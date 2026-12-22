# sysperf-recorder

Records performance data of Linux devices. Successor of the Python tool `perf_capture`, in development.

What works today: the scenario `base_load` records the **CPU counters only**, of **the machine the program runs on**.
Memory, processes, other devices and summaries are not there yet.

## Use

Write a `config.yaml`:

```yaml
host:
  connection: local      # the only type so far; mandatory
result_dir: ./result/    # optional; relative to the current directory
```

Record:

```sh
cargo run --release -- test base_load -n IDLE -t 60
```

| Option | Meaning | Default |
|---|---|---|
| `-n`, `--name` | recording name | the scenario name in capitals |
| `-t`, `--time` | recording time in seconds, at least 1 | 360 |
| `-c`, `--config` | configuration file | `config.yaml` in the current directory |

## Result

Each recording gets the new directory `<result_dir>/<YYYYmmddHHMMSS>_<name>` (local time); its path is printed when
the recording ends, after a failure too. `sysStat.csv` in it has one row every 4 seconds, fields separated by `;`:

| Column | Meaning |
|---|---|
| `host_time` | local time `HH:MM:SS` of the sample |
| `marker` | phase of the scenario (`Test_Main`) |
| `uptime`, `idle` (third and fourth column) | seconds since start, and seconds idle summed over all cores (`/proc/uptime`) |
| `idle_proc` | percent of the time the cores were idle since the previous row; empty in the first row |
| `user` to `guest_nice` | counters of the `cpu` line of `/proc/stat`, in clock ticks; empty if the kernel lacks one |

## Exit status

| Code | Meaning |
|---|---|
| 0 | the recording succeeded |
| 1 | it failed; the cause is one line on standard error, and rows already written are kept |
| 2 | wrong arguments |

[Differences from the Python tool](docs/python-differences.md).

## License

MIT, see [LICENSE](LICENSE).
