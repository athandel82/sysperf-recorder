# `BASE_LOAD`

Baseline `synthetic-1.0` · start `2026-12-22 09:30:00` · 600 s · 4 cores

**⚠ Needs attention** — Exceeded: CPU load high, swap grows, suspected leak. Mean CPU load 44.7 %, lowest available memory 1588.5 MB (41.4 %).

1. **`media_server` keeps growing: suspected leak**  
   +85.2 MB in 10 minutes, 8.1 MB/min, from 0 s on; between the snapshots +96.7 MB with swap, of it heap +64.5 MB. Next: record longer, look at its heap.
2. **`nav_engine` keeps growing: suspected leak**  
   +24.5 MB in 10 minutes, 2.0 MB/min, from 0 s on; between the snapshots +35.2 MB with swap, of it heap +23.4 MB. Next: record longer, look at its heap.
3. **CPU load at or above 80 % for 48 s**  
   Highest 85.3 % at 344 s, between 252 and 384 s; disk wait 1.3 %. Next: see what ran then.
4. **Swap use grew by 127.0 MB**  
   From 3.9 to 130.9 MB, highest 181.9 MB at 396 s. Next: check the swappiness of the device.
5. **`media_server` and `nav_engine` use 71.4 % of the CPU time of all processes**  
   Peaks 112.9 % and 153.5 % of one core. Next: start here if the load has to go down.

![CPU load was at or above 80 % for 48 s](report-cpu-load.svg)

![Memory is not short: at least 41 % stayed available](report-memory-available.svg)

![`media_server` and `nav_engine` use the most CPU](report-process-cpu.svg)

![Memory of `media_server` and `nav_engine` keeps growing](report-process-memory.svg)

## Details

| Mean CPU load | Lowest available memory | Disk wait | Suspected leaks |
|---|---|---|---|
| 44.7 % (highest 85.3 %) | 1588.5 MB (41.4 % of 3840.0 MB) | 1.3 % (limit 10 %) | 2 (processes) |

### Health

| Check | Figure | Limit | Result |
|---|---|---|---|
| Restart | none | none allowed | ✔ ok |
| CPU load high | 48 s at or above 80 % | at least 30 s | ⚠ exceeded |
| Memory short | lowest available 41.4 % | below 20 % (Unhealthy below 5 %) | ✔ ok |
| Swap grows | +127.0 MB | at least 50 MB | ⚠ exceeded |
| Disk wait | mean 1.3 % | at least 10 % | ✔ ok |
| Suspected leak | 2 processes | rises in at least 80 % of the steps, 10 MB and 1 MB/min | ⚠ exceeded |

### Processes by CPU

Mean over the recording; peak is the highest value between two process samples.

| Program | PID | Mean, % of one core | Peak, % of one core | Peak at |
|---|---|---|---|---|
| `media_server` | 533 | 54.3 | 112.9 | 350 s |
| `nav_engine` | 561 | 52.6 | 153.5 | 310 s |
| `hmi_shell` | 602 | 17.9 | 60.1 | 410 s |
| `ota_agent` | 702 | 9.0 | 74.2 | 510 s |
| `sensor_hub` | 640 | 7.1 | 8.8 | 530 s |
| `netlinkd` | 418 | 4.1 | 18.8 | 470 s |
| `journald` | 212 | 2.8 | 7.6 | 230 s |
| `diag service` | 755 | 1.2 | 1.3 | 600 s |
| `systemd` | 1 | 0.6 | 0.7 | 600 s |

### Processes by memory

Start, end, growth: rss. With swap and heap: the memory maps at the start and the end.

| Program | PID | Start MB | End MB | Growth MB | MB per minute | With swap MB | Of it heap MB |
|---|---|---|---|---|---|---|---|
| `media_server` | 533 | 132.5 | 217.7 | +85.2 | 8.1 | +96.7 | +64.5 |
| `nav_engine` | 561 | 178.4 | 202.9 | +24.5 | 2.0 | +35.2 | +23.4 |
| `journald` | 212 | 8.0 | 7.6 | -0.4 | -0.1 | +0.0 | +0.0 |
| `diag service` | 755 | 9.2 | 8.7 | -0.5 | -0.1 | +0.0 | +0.0 |
| `systemd` | 1 | 10.6 | 10.1 | -0.5 | -0.1 | +0.0 | +0.0 |
| `netlinkd` | 418 | 11.3 | 10.8 | -0.6 | -0.1 | +0.0 | +0.0 |
| `sensor_hub` | 640 | 13.3 | 12.6 | -0.7 | -0.1 | +0.0 | +0.0 |
| `ota_agent` | 702 | 25.9 | 24.6 | -1.3 | -0.2 | +0.0 | +0.0 |
| `hmi_shell` | 602 | 145.2 | 138.0 | -7.3 | -1.0 | +0.0 | +0.0 |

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
