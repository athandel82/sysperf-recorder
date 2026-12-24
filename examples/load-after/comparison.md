# Comparison of `BASE_LOAD` and `BASE_LOAD_NEW_BUILD`

- Before: `load` · Baseline `synthetic-1.0` · start `2026-12-22 09:30:00` · 600 s · 4 cores
- After: `load-after` · Baseline `synthetic-1.1` · start `2026-12-23 09:30:00` · 600 s · 4 cores

**⚠ Got worse** — Worse: available memory, CPU load, 2 programs.

1. **Lowest available memory fell by 6.3 points**  
   From 41.4 to 35.0 % of the total. Next: see which program grew.
2. **Mean CPU load rose by 7.4 points**  
   From 44.7 to 52.2 % of all cores. Next: see which program grew.
3. **`sensor_hub` has a suspected leak**  
   It grew by 35.3 MB, before by -0.7 MB. Next: see its course in report.md.
4. **`hmi_shell` uses 210.0 MB more memory**  
   From 141.6 to 351.6 MB (+148 %). Next: compare its heap in both reports.
5. **`hmi_shell` uses 24.0 points more CPU**  
   From 17.9 to 41.9 % of one core (+134 %). Next: compare its load in both reports.

## Details

| Figure | Before | After | Change | Limit | Result |
|---|---|---|---|---|---|
| Restart of the device | no | no | – | – | ✔ ok |
| Lowest available memory | 41.4 % | 35.0 % | -6.3 points | 5 points | ⚠ worse |
| Mean CPU load | 44.7 % | 52.2 % | +7.4 points | 5 points | ⚠ worse |
| Disk wait | 1.3 % | 1.3 % | +0.0 points | 5 points | ✔ ok |
| Swap growth | 127.0 MB | 133.8 MB | +6.8 MB | 50 MB | ✔ ok |
| Suspected leaks | 2 | 3 | +1 | 10 MB more growth | ⚠ worse |

Worse suspected leak: `sensor_hub`

### Programs by memory

Mean resident memory (rss) over the process samples, in MB; the processes of one name added up.

| Program | Before | After | Change | Result |
|---|---|---|---|---|
| `hmi_shell` | 141.6 | 351.6 | +210.0 | ⚠ worse |
| `sensor_hub` | 12.9 | 30.9 | +18.0 | ✔ ok |
| `nav_engine` | 190.9 | 196.9 | +6.0 | ✔ ok |
| `journald` | 7.8 | 9.8 | +2.0 | ✔ ok |
| `diag service` | 8.9 | 8.9 | +0.0 | ✔ ok |
| `media_server` | 175.7 | 175.7 | +0.0 | ✔ ok |
| `netlinkd` | 11.0 | 11.0 | +0.0 | ✔ ok |
| `ota_agent` | 25.2 | 25.2 | +0.0 | ✔ ok |
| `systemd` | 10.4 | 10.4 | +0.0 | ✔ ok |

### Programs by CPU

CPU time between the first and the last process sample, in percent of one core; the processes of one name added up.

| Program | Before | After | Change | Result |
|---|---|---|---|---|
| `hmi_shell` | 17.9 | 41.9 | +24.0 | ⚠ worse |
| `netlinkd` | 4.1 | 7.6 | +3.5 | ✔ ok |
| `media_server` | 54.3 | 56.8 | +2.5 | ✔ ok |
| `diag service` | 1.2 | 1.2 | +0.0 | ✔ ok |
| `journald` | 2.8 | 2.8 | +0.0 | ✔ ok |
| `nav_engine` | 52.6 | 52.6 | +0.0 | ✔ ok |
| `ota_agent` | 9.0 | 9.0 | +0.0 | ✔ ok |
| `sensor_hub` | 7.1 | 7.1 | +0.0 | ✔ ok |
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
