# `TOP_COMPARE`

Baseline `synthetic-1.0` · start `2026-12-22 10:30:00` · 60 s · 4 cores

**✔ Healthy** — No limit is exceeded. Mean CPU load 37.4 %, lowest available memory 3080.2 MB (80.2 %). Not checked: suspected leak.

1. **`hmi_shell` and `nav_engine` use 59.7 % of the CPU time of all processes**  
   Peaks 67.2 % and 39.8 % of one core. Next: start here if the load has to go down.

![CPU load was at or above 80 % for 4 s](report-cpu-load.svg)

![Memory is not short: at least 80 % stayed available](report-memory-available.svg)

![`hmi_shell` and `nav_engine` use the most CPU](report-process-cpu.svg)

![`nav_engine` and `hmi_shell` hold the most memory](report-process-memory.svg)

## Details

| Mean CPU load | Lowest available memory | Disk wait | Suspected leaks |
|---|---|---|---|
| 37.4 % (highest 85.2 %) | 3080.2 MB (80.2 % of 3840.0 MB) | 0.7 % (limit 10 %) | – |

### Not in this report

- suspected leaks: fewer than 10 process samples after the first 120 s of uptime

### Health

| Check | Figure | Limit | Result |
|---|---|---|---|
| Restart | none | none allowed | ✔ ok |
| CPU load high | 4 s at or above 80 % | at least 30 s | ✔ ok |
| Memory short | lowest available 80.2 % | below 20 % (Unhealthy below 5 %) | ✔ ok |
| Swap grows | +0.0 MB | at least 50 MB | ✔ ok |
| Disk wait | mean 0.7 % | at least 10 % | ✔ ok |
| Suspected leak | – | rises in at least 80 % of the steps, 10 MB and 1 MB/min | – not checked |

### Processes by CPU

Mean over the recording; peak is the highest value between two process samples.

| Program | PID | Mean, % of one core | Peak, % of one core | Peak at |
|---|---|---|---|---|
| `hmi_shell` | 602 | 39.9 | 67.2 | 51 s |
| `nav_engine` | 561 | 37.0 | 39.8 | 60 s |
| `media_server` | 533 | 31.5 | 33.5 | 31 s |
| `sensor_hub` | 640 | 6.5 | 6.8 | 31 s |
| `netlinkd` | 418 | 3.8 | 3.9 | 60 s |
| `journald` | 212 | 3.4 | 4.0 | 31 s |
| `kworker/u8:2` | 1042 | 2.9 | 4.3 | 31 s |
| `ota_agent` | 702 | 1.5 | 1.8 | 31 s |
| `diag service` | 755 | 1.5 | 2.0 | 11 s |
| `systemd` | 1 | 0.7 | 0.9 | 31 s |

### Processes by memory

The processes that grew most and the 10 largest. Start, end, growth, peak: rss in the process samples. With swap and heap: the memory maps at the start and the end.

| Program | PID | Start MB | End MB | Growth MB | Peak MB | Peak at | MB per minute | With swap MB | Of it heap MB |
|---|---|---|---|---|---|---|---|---|---|
| `hmi_shell` | 602 | 140.8 | 155.5 | +14.6 | 169.9 | 31 s | 16.9 | +14.6 | +14.6 |
| `media_server` | 533 | 128.1 | 133.0 | +4.9 | 135.8 | 51 s | 4.8 | +4.9 | +4.9 |
| `nav_engine` | 561 | 162.4 | 164.3 | +2.0 | 167.1 | 31 s | 1.1 | +2.0 | +2.0 |
| `journald` | 212 | 7.7 | 7.9 | +0.2 | 8.2 | 31 s | 0.2 | +0.2 | +0.2 |
| `ota_agent` | 702 | 23.1 | 23.1 | +0.0 | 23.1 | 0 s | 0.0 | +0.0 | +0.0 |
| `sensor_hub` | 640 | 13.2 | 13.2 | +0.0 | 13.2 | 0 s | 0.0 | +0.0 | +0.0 |
| `netlinkd` | 418 | 11.2 | 11.2 | +0.0 | 11.2 | 0 s | 0.0 | +0.0 | +0.0 |
| `systemd` | 1 | 10.8 | 10.8 | +0.0 | 10.8 | 0 s | 0.0 | +0.0 | +0.0 |
| `diag service` | 755 | 9.2 | 9.2 | +0.0 | 9.2 | 0 s | 0.0 | +0.0 | +0.0 |

### top

Output 9 of 15, of 10:30:32, the busiest one. Load of the device: by `top` 85.5 %, by the counters 85.2 %.

| Program | PID | CPU by `top`, % of one core | Memory by `top`, %MEM | CPU by the recording, % of one core |
|---|---|---|---|---|
| `hmi_shell` | 602 | 131.3 | 4.8 | 67.2 |
| – | 1380 | 96.0 | 1.5 | – |
| `nav_engine` | 561 | 43.6 | 4.3 | 38.8 |
| `media_server` | 533 | 31.0 | 3.4 | 32.8 |
| `journald` | 212 | 6.0 | 0.2 | 4.0 |
| `sensor_hub` | 640 | 6.0 | 0.3 | 6.6 |
| `kworker/u8:2` | 1042 | 5.6 | 0.0 | 2.7 |
| `netlinkd` | 418 | 4.0 | 0.2 | 3.9 |
| `systemd` | 1 | 1.0 | 0.2 | 0.5 |
| `ota_agent` | 702 | 1.0 | 0.6 | 1.6 |

`top` measures for 3 seconds, starting after a CPU sample, while the recording takes about 4 seconds for the device and up to about 20 seconds for the processes, so short bursts differ. `%CPU` of this `top` is a share of one core. The first list of each output is not used, and command lines are left out. – as program: the process sample before this output does not list the process.

### Limits used

| Finding | Limit |
|---|---|
| CPU load high | intervals at or above 80 % of all cores add up to at least 30 s |
| Memory short | available memory below 20 % of the total at any sample; Unhealthy below 5 % |
| Swap grows | used swap at the end at least 50 MB above the start |
| Disk wait | mean iowait at least 10 % of all cores |
| Suspected leak | rss rises in at least 80 % of the steps between process samples, by at least 10 MB in all and at least 1 MB per minute |

Defaults, not yet checked on real devices; set your own under `limits` in the configuration file.

### About the recording

- 15 CPU samples
- 15 memory samples
- 5 process samples
- page size 4 kB, taken from the memory maps
- 0 WARNING and ERROR lines in test.log
