# `BASE_LOAD`

Baseline `synthetic-1.0` · start `2026-12-22 09:30:00` · 600 s · 4 cores

**⚠ Needs attention** — Exceeded: CPU load high, swap grows, suspected leak. Mean CPU load 40.0 %, lowest available memory 3045.3 MB (79.3 %).

1. **`media_server` keeps growing: suspected leak**  
   +85.2 MB in 10 minutes, 8.5 MB/min, from 0 s on; between the snapshots +175.0 MB with swap, of it heap +149.2 MB. Next: record longer, look at its heap.
2. **`nav_engine` keeps growing: suspected leak**  
   +24.5 MB in 10 minutes, 2.5 MB/min, from 0 s on; between the snapshots +61.6 MB with swap, of it heap +54.7 MB. Next: record longer, look at its heap.
3. **CPU load at or above 80 % for 44 s**  
   Highest 91.0 % at 356 s, between 292 and 384 s; disk wait 1.4 %. Next: see what ran then.
4. **Swap use grew by 127.1 MB**  
   From 3.9 to 131.0 MB, highest 181.8 MB at 396 s. Next: check the swappiness of the device.
5. **`media_server` and `nav_engine` use 71.9 % of the CPU time of all processes**  
   Peaks 114.1 % and 180.0 % of one core. Next: start here if the load has to go down.

![CPU load was at or above 80 % for 44 s](report-cpu-load.svg)

![Memory is not short: at least 79 % stayed available](report-memory-available.svg)

![`media_server` and `nav_engine` use the most CPU](report-process-cpu.svg)

![Memory of `media_server` and `nav_engine` keeps growing](report-process-memory.svg)

## Details

| Mean CPU load | Lowest available memory | Disk wait | Suspected leaks |
|---|---|---|---|
| 40.0 % (highest 91.0 %) | 3045.3 MB (79.3 % of 3840.0 MB) | 1.4 % (limit 10 %) | 2 (processes) |

### Health

| Check | Figure | Limit | Result |
|---|---|---|---|
| Restart | none | none allowed | ✔ ok |
| CPU load high | 44 s at or above 80 % | at least 30 s | ⚠ exceeded |
| Memory short | lowest available 79.3 % | below 20 % (Unhealthy below 5 %) | ✔ ok |
| Swap grows | +127.1 MB | at least 50 MB | ⚠ exceeded |
| Disk wait | mean 1.4 % | at least 10 % | ✔ ok |
| Suspected leak | 2 processes | rises in at least 80 % of the steps, 10 MB and 1 MB/min | ⚠ exceeded |

### Processes by CPU

Mean over the recording; peak is the highest value between two process samples.

| Program | PID | Mean, % of one core | Peak, % of one core | Peak at |
|---|---|---|---|---|
| `media_server` | 533 | 54.3 | 114.1 | 370 s |
| `nav_engine` | 561 | 52.7 | 180.0 | 370 s |
| `hmi_shell` | 602 | 19.1 | 53.3 | 410 s |
| `ota_agent` | 702 | 9.3 | 73.7 | 510 s |
| `sensor_hub` | 640 | 5.6 | 7.2 | 90 s |
| `netlinkd` | 418 | 4.0 | 17.8 | 470 s |
| `journald` | 212 | 2.8 | 8.1 | 290 s |
| `systemd` | 1 | 0.6 | 1.0 | 230 s |
| `diag service` | 755 | 0.5 | 1.0 | 10 s |

### Processes by memory

The processes that grew most and the 10 largest. Start, end, growth, peak: rss in the process samples. With swap and heap: the memory maps at the start and the end.

| Program | PID | Start MB | End MB | Growth MB | Peak MB | Peak at | MB per minute | With swap MB | Of it heap MB |
|---|---|---|---|---|---|---|---|---|---|
| `media_server` | 533 | 133.0 | 218.2 | +85.2 | 218.2 | 600 s | 8.5 | +175.0 | +149.2 |
| `nav_engine` | 561 | 178.5 | 203.1 | +24.5 | 203.1 | 600 s | 2.5 | +61.6 | +54.7 |
| `hmi_shell` | 602 | 145.3 | 145.3 | +0.0 | 145.3 | 0 s | 0.0 | +0.0 | +0.0 |
| `ota_agent` | 702 | 26.0 | 26.0 | +0.0 | 26.0 | 0 s | 0.0 | +0.0 | +0.0 |
| `sensor_hub` | 640 | 13.4 | 13.4 | +0.0 | 13.4 | 0 s | 0.0 | +0.0 | +0.0 |
| `netlinkd` | 418 | 11.5 | 11.5 | +0.0 | 11.5 | 0 s | 0.0 | +0.0 | +0.0 |
| `systemd` | 1 | 10.8 | 10.8 | +0.0 | 10.8 | 0 s | 0.0 | +0.0 | +0.0 |
| `diag service` | 755 | 9.3 | 9.3 | +0.0 | 9.3 | 0 s | 0.0 | +0.0 | +0.0 |
| `journald` | 212 | 8.1 | 8.1 | +0.0 | 8.1 | 0 s | 0.0 | +0.0 | +0.0 |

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

- 150 CPU samples
- 150 memory samples
- 32 process samples
- page size 4 kB, taken from the memory maps
- 0 WARNING and ERROR lines in test.log
