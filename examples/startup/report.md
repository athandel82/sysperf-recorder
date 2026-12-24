# `STARTUP`

Baseline `synthetic-1.0` · start `2026-12-22 09:30:13` · 136 s · 4 cores

**✔ Healthy** — No limit is exceeded. Mean CPU load 41.1 %, lowest available memory 3205.2 MB (83.5 %). The load settled 57 s after the start. Not checked: suspected leak.

1. **`nav_engine` and `media_server` use 51.0 % of the CPU time of all processes**  
   Peaks 117.8 % and 81.6 % of one core. Next: start here if the load has to go down.

![CPU load was at or above 80 % for 12 s](report-cpu-load.svg)

![Memory is not short: at least 83 % stayed available](report-memory-available.svg)

![`nav_engine` and `media_server` use the most CPU](report-process-cpu.svg)

![`nav_engine` and `hmi_shell` hold the most memory](report-process-memory.svg)

## Details

| Mean CPU load | Lowest available memory | Disk wait | Suspected leaks |
|---|---|---|---|
| 41.1 % (highest 91.0 %) | 3205.2 MB (83.5 % of 3840.0 MB) | 2.9 % (limit 10 %) | – |

### Not in this report

- suspected leaks: fewer than 10 process samples after the first 120 s of uptime
- change of memory with swap and heap: only one snapshot with process memory

### Health

| Check | Figure | Limit | Result |
|---|---|---|---|
| Restart | none | none allowed | ✔ ok |
| CPU load high | 12 s at or above 80 % | at least 30 s | ✔ ok |
| Memory short | lowest available 83.5 % | below 20 % (Unhealthy below 5 %) | ✔ ok |
| Swap grows | +0.0 MB | at least 50 MB | ✔ ok |
| Disk wait | mean 2.9 % | at least 10 % | ✔ ok |
| Suspected leak | – | rises in at least 80 % of the steps, 10 MB and 1 MB/min | – not checked |

### Startup

- The recording began 13 s after the start of the device; what came before is not in it.
- Settled after 57 s: from then on the load stayed below 50 % for at least 30 s.
- Of the processes below, `ota_agent` started last, after 72 s.

| Program | PID | Started after | CPU time until 43 s | CPU time until 103 s |
|---|---|---|---|---|
| `nav_engine` | 561 | 34 s | 16.6 s | 57.5 s |
| `hmi_shell` | 602 | 16 s | 25.4 s | 36.0 s |
| `media_server` | 533 | 21 s | 18.5 s | 29.8 s |
| `ota_agent` | 702 | 72 s | – | 15.6 s |
| `systemd` | 1 | 1 s | 11.1 s | 11.7 s |
| `sensor_hub` | 640 | 11 s | 7.1 s | 11.6 s |
| `netlinkd` | 418 | 9 s | 7.7 s | 9.6 s |
| `udevd` | 245 | 3 s | 8.0 s | 8.2 s |
| `journald` | 212 | 3 s | 6.8 s | 8.0 s |
| `diag service` | 755 | 48 s | – | 3.3 s |

CPU time after the last process sample of the first 60 and 120 s is not counted. Processes that ended between two samples are not listed.

The processes that used the most CPU time while the device started: `KPI_StartupTop_60.txt`, `KPI_StartupTop_120.txt`.

### Processes by CPU

Mean over the recording; peak is the highest value between two process samples.

| Program | PID | Mean, % of one core | Peak, % of one core | Peak at |
|---|---|---|---|---|
| `nav_engine` | 561 | 46.0 | 117.8 | 50 s |
| `media_server` | 533 | 24.5 | 81.6 | 30 s |
| `hmi_shell` | 602 | 24.1 | 74.0 | 30 s |
| `ota_agent` | 702 | 15.7 | 33.8 | 90 s |
| `sensor_hub` | 640 | 10.1 | 32.9 | 10 s |
| `netlinkd` | 418 | 6.2 | 28.9 | 10 s |
| `journald` | 212 | 3.7 | 16.5 | 10 s |
| `systemd` | 1 | 3.6 | 26.1 | 10 s |
| `udevd` | 245 | 2.2 | 17.6 | 10 s |
| `diag service` | 755 | 0.8 | 2.5 | 70 s |

### Processes by memory

The processes that grew most and the 10 largest. Start, end, growth, peak: rss in the process samples. With swap and heap: the memory maps at the start and the end.

| Program | PID | Start MB | End MB | Growth MB | Peak MB | Peak at | MB per minute | With swap MB | Of it heap MB |
|---|---|---|---|---|---|---|---|---|---|
| `media_server` | 533 | 55.8 | 125.2 | +69.4 | 125.2 | 30 s | 18.9 | – | – |
| `nav_engine` | 561 | 111.8 | 168.8 | +56.9 | 168.8 | 50 s | 20.5 | – | – |
| `hmi_shell` | 602 | 92.2 | 138.5 | +46.3 | 138.5 | 30 s | 12.6 | – | – |
| `ota_agent` | 702 | 20.4 | 26.0 | +5.6 | 26.0 | 90 s | 4.1 | – | – |
| `sensor_hub` | 640 | 9.1 | 13.4 | +4.3 | 13.4 | 30 s | 1.2 | – | – |
| `netlinkd` | 418 | 8.5 | 11.5 | +3.0 | 11.5 | 30 s | 0.8 | – | – |
| `journald` | 212 | 7.0 | 8.1 | +1.1 | 8.1 | 10 s | 0.2 | – | – |
| `systemd` | 1 | 9.8 | 10.8 | +0.9 | 10.8 | 10 s | 0.2 | – | – |
| `udevd` | 245 | 5.9 | 6.8 | +0.9 | 6.8 | 10 s | 0.2 | – | – |
| `diag service` | 755 | 8.5 | 9.3 | +0.8 | 9.3 | 70 s | 0.4 | – | – |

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
