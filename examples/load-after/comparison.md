# Comparison of `BASE_LOAD` and `BASE_LOAD_NEW_BUILD`

- Before: `load` · Baseline `synthetic-1.0` · start `2026-12-22 09:30:00` · 600 s · 4 cores
- After: `load-after` · Baseline `synthetic-1.1` · start `2026-12-23 09:30:00` · 600 s · 4 cores

**⚠ Got worse** — Worse: available memory, CPU load, 2 programs.

1. **Lowest available memory fell by 6.6 points**  
   From 79.3 to 72.7 % of the total. Next: see which program grew.
2. **Mean CPU load rose by 7.8 points**  
   From 40.0 to 47.8 % of all cores. Next: see which program grew.
3. **`sensor_hub` has a suspected leak**  
   It grew by 35.3 MB, before by 0.0 MB. Next: see its course in report.md.
4. **`hmi_shell` uses 210.0 MB more memory**  
   From 145.3 to 355.3 MB (+144 %). Next: compare its heap in both reports.
5. **`hmi_shell` uses 23.7 points more CPU**  
   From 19.1 to 42.9 % of one core (+124 %). Next: compare its load in both reports.

## Details

| Figure | Before | After | Change | Limit | Result |
|---|---|---|---|---|---|
| Restart of the device | no | no | – | – | ✔ ok |
| Lowest available memory | 79.3 % | 72.7 % | -6.6 points | 5 points | ⚠ worse |
| Mean CPU load | 40.0 % | 47.8 % | +7.8 points | 5 points | ⚠ worse |
| Disk wait | 1.4 % | 1.4 % | +0.0 points | 5 points | ✔ ok |
| Swap growth | 127.1 MB | 133.9 MB | +6.8 MB | 50 MB | ✔ ok |
| Suspected leaks | 2 | 3 | +1 | 10 MB more growth | ⚠ worse |

Worse suspected leak: `sensor_hub`

### Programs by memory

Mean resident memory (rss) over the process samples, in MB; the processes of one name added up.

| Program | Before | After | Change | Result |
|---|---|---|---|---|
| `hmi_shell` | 145.3 | 355.3 | +210.0 | ⚠ worse |
| `sensor_hub` | 13.4 | 31.1 | +17.6 | ✔ ok |
| `nav_engine` | 190.8 | 196.8 | +6.0 | ✔ ok |
| `journald` | 8.1 | 10.1 | +2.0 | ✔ ok |
| `diag service` | 9.3 | 9.3 | +0.0 | ✔ ok |
| `media_server` | 175.6 | 175.6 | +0.0 | ✔ ok |
| `netlinkd` | 11.5 | 11.5 | +0.0 | ✔ ok |
| `ota_agent` | 26.0 | 26.0 | +0.0 | ✔ ok |
| `systemd` | 10.8 | 10.8 | +0.0 | ✔ ok |

### Programs by CPU

CPU time between the first and the last process sample, in percent of one core; the processes of one name added up.

| Program | Before | After | Change | Result |
|---|---|---|---|---|
| `hmi_shell` | 19.1 | 42.9 | +23.7 | ⚠ worse |
| `netlinkd` | 4.0 | 8.0 | +4.0 | ✔ ok |
| `media_server` | 54.3 | 57.8 | +3.4 | ✔ ok |
| `nav_engine` | 52.7 | 52.5 | -0.2 | ✔ ok |
| `ota_agent` | 9.3 | 9.5 | +0.2 | ✔ ok |
| `journald` | 2.8 | 2.7 | -0.1 | ✔ ok |
| `sensor_hub` | 5.6 | 5.7 | +0.1 | ✔ ok |
| `diag service` | 0.5 | 0.5 | +0.0 | ✔ ok |
| `systemd` | 0.6 | 0.6 | +0.0 | ✔ ok |

### Limits used

| Figure | Worse when |
|---|---|
| Lowest available memory | fell by at least 5 points of the total |
| Mean CPU load | rose by at least 5 points |
| Disk wait | rose by at least 5 points |
| Swap growth | higher by at least 50 MB |
| Suspected leaks | a new one whose growth is higher by at least 10 MB, or one of both by more than 10 MB |
| Programs by CPU | rose by at least 10 points of one core and by 20 % of the earlier value |
| Programs by memory | rose by at least 20 MB and by 20 % of the earlier value |

Defaults, not yet checked on real devices; set your own under `comparison` in the configuration file.

### How to read this

- One recording each: a difference can be chance. Record both again before you call it a regression.
- The CPU load is compared by its mean: a short peak does not show.
