# `BASE_LOAD_NEW_BUILD`

Baseline `synthetic-1.1` · start `2026-12-23 09:30:00` · 600 s · 4 cores

**⚠ Needs attention** — Exceeded: CPU load high, swap grows, suspected leak. Mean CPU load 47.8 %, lowest available memory 2791.6 MB (72.7 %).

1. **`media_server` keeps growing: suspected leak**  
   +85.2 MB in 10 minutes, 8.5 MB/min, from 0 s on; between the snapshots +181.8 MB with swap, of it heap +156.0 MB. Next: record longer, look at its heap.
2. **`sensor_hub` keeps growing: suspected leak**  
   +35.3 MB in 10 minutes, 3.5 MB/min, from 0 s on; between the snapshots +35.3 MB with swap, of it heap +35.3 MB. Next: record longer, look at its heap.
3. **1 more process keeps growing**  
   A suspected leak, see Processes by memory. Next: record longer, look at its heap.
4. **CPU load at or above 80 % for 100 s**  
   Highest 94.3 % at 304 s, between 260 and 392 s; disk wait 1.4 %. Next: see what ran then.
5. **Swap use grew by 133.9 MB**  
   From 3.9 to 137.8 MB, highest 187.7 MB at 396 s. Next: check the swappiness of the device.

1 more: see Health.

![CPU load was at or above 80 % for 100 s](report-cpu-load.svg)

![Memory is not short: at least 72 % stayed available](report-memory-available.svg)

![`media_server` and `nav_engine` use the most CPU](report-process-cpu.svg)

![Memory of `media_server` and `sensor_hub` keeps growing](report-process-memory.svg)

## Details

| Mean CPU load | Lowest available memory | Disk wait | Suspected leaks |
|---|---|---|---|
| 47.8 % (highest 94.3 %) | 2791.6 MB (72.7 % of 3840.0 MB) | 1.4 % (limit 10 %) | 3 (processes) |

### Health

| Check | Figure | Limit | Result |
|---|---|---|---|
| Restart | none | none allowed | ✔ ok |
| CPU load high | 100 s at or above 80 % | at least 30 s | ⚠ exceeded |
| Memory short | lowest available 72.7 % | below 20 % (Unhealthy below 5 %) | ✔ ok |
| Swap grows | +133.9 MB | at least 50 MB | ⚠ exceeded |
| Disk wait | mean 1.4 % | at least 10 % | ✔ ok |
| Suspected leak | 3 processes | rises in at least 80 % of the steps, 10 MB and 1 MB/min | ⚠ exceeded |

### Processes by CPU

Mean over the recording; peak is the highest value between two process samples.

| Program | PID | Mean, % of one core | Peak, % of one core | Peak at |
|---|---|---|---|---|
| `media_server` | 547 | 57.8 | 115.3 | 330 s |
| `nav_engine` | 574 | 52.5 | 162.2 | 370 s |
| `hmi_shell` | 611 | 42.9 | 76.4 | 410 s |
| `ota_agent` | 719 | 9.5 | 75.5 | 510 s |
| `netlinkd` | 431 | 8.0 | 21.3 | 470 s |
| `sensor_hub` | 655 | 5.7 | 7.6 | 10 s |
| `journald` | 208 | 2.7 | 8.0 | 250 s |
| `systemd` | 1 | 0.6 | 1.0 | 230 s |
| `diag service` | 768 | 0.5 | 1.0 | 600 s |

### Processes by memory

The processes that grew most and the 10 largest. Start, end, growth, peak: rss in the process samples. With swap and heap: the memory maps at the start and the end.

| Program | PID | Start MB | End MB | Growth MB | Peak MB | Peak at | MB per minute | With swap MB | Of it heap MB |
|---|---|---|---|---|---|---|---|---|---|
| `media_server` | 547 | 133.0 | 218.2 | +85.2 | 218.2 | 600 s | 8.5 | +181.8 | +156.0 |
| `sensor_hub` | 655 | 13.4 | 48.7 | +35.3 | 48.7 | 600 s | 3.5 | +35.3 | +35.3 |
| `nav_engine` | 574 | 184.5 | 209.0 | +24.5 | 209.0 | 600 s | 2.5 | +61.6 | +54.7 |
| `hmi_shell` | 611 | 355.3 | 355.3 | +0.0 | 355.3 | 0 s | 0.0 | +0.0 | +0.0 |
| `ota_agent` | 719 | 26.0 | 26.0 | +0.0 | 26.0 | 0 s | 0.0 | +0.0 | +0.0 |
| `netlinkd` | 431 | 11.5 | 11.5 | +0.0 | 11.5 | 0 s | 0.0 | +0.0 | +0.0 |
| `systemd` | 1 | 10.8 | 10.8 | +0.0 | 10.8 | 0 s | 0.0 | +0.0 | +0.0 |
| `journald` | 208 | 10.1 | 10.1 | +0.0 | 10.1 | 0 s | 0.0 | +0.0 | +0.0 |
| `diag service` | 768 | 9.3 | 9.3 | +0.0 | 9.3 | 0 s | 0.0 | +0.0 | +0.0 |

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
