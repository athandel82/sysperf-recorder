# `SHORT`

Baseline `synthetic-1.0` · start `2026-12-22 10:00:00` · 40 s · 4 cores

**✔ Healthy** — No limit is exceeded. Mean CPU load 20.3 %, lowest available memory 3181.6 MB (82.9 %). Not checked: suspected leak.

1. **`media_server` and `nav_engine` use 62.3 % of the CPU time of all processes**  
   Peaks 30.9 % and 17.7 % of one core. Next: start here if the load has to go down.

![CPU load stayed below 80 %](report-cpu-load.svg)

![Memory is not short: at least 82 % stayed available](report-memory-available.svg)

![`media_server` and `nav_engine` use the most CPU](report-process-cpu.svg)

![`nav_engine` and `hmi_shell` hold the most memory](report-process-memory.svg)

## Details

| Mean CPU load | Lowest available memory | Disk wait | Suspected leaks |
|---|---|---|---|
| 20.3 % (highest 24.0 %) | 3181.6 MB (82.9 % of 3840.0 MB) | 0.5 % (limit 10 %) | – |

### Not in this report

- suspected leaks: fewer than 10 process samples after the first 120 s of uptime

### Health

| Check | Figure | Limit | Result |
|---|---|---|---|
| Restart | none | none allowed | ✔ ok |
| CPU load high | 0 s at or above 80 % | at least 30 s | ✔ ok |
| Memory short | lowest available 82.9 % | below 20 % (Unhealthy below 5 %) | ✔ ok |
| Swap grows | +0.0 MB | at least 50 MB | ✔ ok |
| Disk wait | mean 0.5 % | at least 10 % | ✔ ok |
| Suspected leak | – | rises in at least 80 % of the steps, 10 MB and 1 MB/min | – not checked |

### Processes by CPU

Mean over the recording; peak is the highest value between two process samples.

| Program | PID | Mean, % of one core | Peak, % of one core | Peak at |
|---|---|---|---|---|
| `media_server` | 533 | 29.5 | 30.9 | 30 s |
| `nav_engine` | 561 | 16.7 | 17.7 | 30 s |
| `hmi_shell` | 602 | 9.3 | 9.8 | 30 s |
| `sensor_hub` | 640 | 6.4 | 6.8 | 30 s |
| `netlinkd` | 418 | 4.3 | 4.8 | 30 s |
| `journald` | 212 | 2.7 | 3.0 | 40 s |
| `ota_agent` | 702 | 1.6 | 1.8 | 30 s |
| `diag service` | 755 | 1.6 | 2.0 | 10 s |
| `kworker/u8:2` | 1042 | 1.3 | 1.6 | 30 s |
| `systemd` | 1 | 0.7 | 0.9 | 30 s |

### Processes by memory

The processes that grew most and the 10 largest. Start, end, growth, peak: rss in the process samples. With swap and heap: the memory maps at the start and the end.

| Program | PID | Start MB | End MB | Growth MB | Peak MB | Peak at | MB per minute | With swap MB | Of it heap MB |
|---|---|---|---|---|---|---|---|---|---|
| `media_server` | 533 | 128.1 | 135.7 | +7.5 | 135.7 | 40 s | 7.6 | +7.5 | +7.5 |
| `nav_engine` | 561 | 162.4 | 165.6 | +3.3 | 167.3 | 30 s | 5.4 | +3.3 | +3.3 |
| `journald` | 212 | 7.7 | 8.1 | +0.4 | 8.2 | 30 s | 0.7 | +0.4 | +0.4 |
| `hmi_shell` | 602 | 140.8 | 140.8 | +0.0 | 140.8 | 0 s | 0.0 | +0.0 | +0.0 |
| `ota_agent` | 702 | 23.1 | 23.1 | +0.0 | 23.1 | 0 s | 0.0 | +0.0 | +0.0 |
| `sensor_hub` | 640 | 13.2 | 13.2 | +0.0 | 13.2 | 0 s | 0.0 | +0.0 | +0.0 |
| `netlinkd` | 418 | 11.2 | 11.2 | +0.0 | 11.2 | 0 s | 0.0 | +0.0 | +0.0 |
| `systemd` | 1 | 10.8 | 10.8 | +0.0 | 10.8 | 0 s | 0.0 | +0.0 | +0.0 |
| `diag service` | 755 | 9.2 | 9.2 | +0.0 | 9.2 | 0 s | 0.0 | +0.0 | +0.0 |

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

- 10 CPU samples
- 10 memory samples
- 4 process samples
- page size 4 kB, taken from the memory maps
- 0 WARNING and ERROR lines in test.log
