# `STARTUP`

Baseline `synthetic-1.0` · start `2026-12-22 09:30:00` · 136 s · 4 cores

**✔ Healthy** — No limit is exceeded. Mean CPU load 45.9 %, lowest available memory 2768.3 MB (72.1 %). The load settled 62 s after the start. Not checked: suspected leak.

1. **`nav_engine` and `media_server` use 51.6 % of the CPU time of all processes**  
   Peaks 108.2 % and 74.8 % of one core. Next: start here if the load has to go down.

![CPU load was at or above 80 % for 20 s](report-cpu-load.svg)

![Memory is not short: at least 72 % stayed available](report-memory-available.svg)

![`nav_engine` and `media_server` use the most CPU](report-process-cpu.svg)

![`nav_engine` and `hmi_shell` hold the most memory](report-process-memory.svg)

## Details

| Mean CPU load | Lowest available memory | Disk wait | Suspected leaks |
|---|---|---|---|
| 45.9 % (highest 98.4 %) | 2768.3 MB (72.1 % of 3840.0 MB) | 3.1 % (limit 10 %) | – |

### Not in this report

- suspected leaks: fewer than 10 process samples after the first 120 s of uptime
- change of memory with swap and heap: only one snapshot with process memory

### Health

| Check | Figure | Limit | Result |
|---|---|---|---|
| Restart | none | none allowed | ✔ ok |
| CPU load high | 20 s at or above 80 % | at least 30 s | ✔ ok |
| Memory short | lowest available 72.1 % | below 20 % (Unhealthy below 5 %) | ✔ ok |
| Swap grows | +0.0 MB | at least 50 MB | ✔ ok |
| Disk wait | mean 3.1 % | at least 10 % | ✔ ok |
| Suspected leak | – | rises in at least 80 % of the steps, 10 MB and 1 MB/min | – not checked |

### Startup

- The recording began 14 s after the start of the device; what came before is not in it.
- Settled after 62 s: from then on the load stayed below 50 % for at least 30 s.
- Of the processes below, `ota_agent` started last, after 72 s.

| Program | PID | Started after | CPU time until 44 s | CPU time until 104 s |
|---|---|---|---|---|
| `nav_engine` | 561 | 34 s | 16.9 s | 58.2 s |
| `hmi_shell` | 602 | 16 s | 25.9 s | 36.9 s |
| `media_server` | 533 | 21 s | 18.6 s | 31.0 s |
| `ota_agent` | 702 | 72 s | – | 11.7 s |
| `systemd` | 1 | 1 s | 9.9 s | 10.8 s |
| `sensor_hub` | 640 | 11 s | 6.0 s | 10.5 s |
| `netlinkd` | 418 | 9 s | 7.6 s | 9.9 s |
| `journald` | 212 | 3 s | 6.6 s | 8.4 s |
| `udevd` | 245 | 3 s | 7.5 s | 7.8 s |
| `diag service` | 755 | 48 s | – | 3.8 s |

CPU time after the last process sample of the first 60 and 120 s is not counted. Processes that ended between two samples are not listed.

The processes that used the most CPU time while the device started: `KPI_StartupTop_60.txt`, `KPI_StartupTop_120.txt`.

### Processes by CPU

Mean over the recording; peak is the highest value between two process samples.

| Program | PID | Mean, % of one core | Peak, % of one core | Peak at |
|---|---|---|---|---|
| `nav_engine` | 561 | 46.8 | 108.2 | 50 s |
| `media_server` | 533 | 24.3 | 74.8 | 30 s |
| `hmi_shell` | 602 | 23.5 | 69.5 | 30 s |
| `ota_agent` | 702 | 14.2 | 27.5 | 90 s |
| `sensor_hub` | 640 | 9.2 | 24.3 | 10 s |
| `netlinkd` | 418 | 6.4 | 26.5 | 10 s |
| `journald` | 212 | 4.4 | 17.0 | 10 s |
| `systemd` | 1 | 3.6 | 21.0 | 10 s |
| `udevd` | 245 | 2.0 | 16.2 | 10 s |
| `diag service` | 755 | 1.7 | 3.1 | 70 s |

### Processes by memory

Start, end, growth: rss. With swap and heap: the memory maps at the start and the end.

| Program | PID | Start MB | End MB | Growth MB | MB per minute | With swap MB | Of it heap MB |
|---|---|---|---|---|---|---|---|
| `systemd` | 1 | 10.6 | 10.6 | +0.0 | 0.0 | – | – |
| `journald` | 212 | 8.0 | 8.0 | +0.0 | 0.0 | – | – |
| `udevd` | 245 | 6.8 | 6.8 | +0.0 | 0.0 | – | – |
| `netlinkd` | 418 | 11.3 | 11.3 | +0.0 | 0.0 | – | – |
| `media_server` | 533 | 126.7 | 126.7 | +0.0 | 0.0 | – | – |
| `nav_engine` | 561 | 170.6 | 170.6 | +0.0 | 0.0 | – | – |
| `hmi_shell` | 602 | 140.3 | 140.3 | +0.0 | 0.0 | – | – |
| `sensor_hub` | 640 | 13.3 | 13.3 | +0.0 | 0.0 | – | – |
| `ota_agent` | 702 | 25.9 | 25.9 | +0.0 | 0.0 | – | – |
| `diag service` | 755 | 9.2 | 9.2 | +0.0 | 0.0 | – | – |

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

- 34 CPU samples
- 34 memory samples
- 9 process samples
- page size 4 kB, taken from the memory maps
- 0 WARNING and ERROR lines in test.log
