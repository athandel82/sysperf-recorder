# Glossary: sysperf-recorder

| Term | Meaning |
|---|---|
| device | the Linux machine that is recorded |
| device command | a shell command run on the device |
| recording | one run of a scenario and its files |
| recording name | the name of a recording, part of the name of its result directory |
| recording time | the length of the phase `Test_Main`, given with `-t` |
| scenario | what is done while the device is recorded |
| marker | the phase of the scenario a row belongs to |
| activity | what the program runs on the device between the samples of the recording time: nothing, file reads or `top` |
| CPU sample | `/proc/uptime` and the cpu lines of `/proc/stat`, read by one device command |
| memory sample | `/proc/meminfo`, read by the same device command as a CPU sample |
| process sample | a CPU sample and `/proc/[pid]/stat` of every process, read by one device command |
| process memory sample | `/proc/[pid]/smaps` of every process of a process sample that has memory of its own (`vsize` not 0), read by one device command per 20 processes |
| library | the file of a memory mapping, by its name without directory; `[heap]` and the like as the kernel names them, `[anonymous]` without a name |
| snapshot | a process sample and, unless excluded, a process memory sample |
| sample | a CPU sample, a memory sample, a process sample or a process memory sample |
| baseline | the first word of the device's `/etc/issue`, `unknown` without one |
| core | a `cpu<N>` line of `/proc/stat` |
| idle share | difference of the idle time divided by difference of the uptime and by the number of cores, between the CPU counters of two samples of one CSV file, rounded to a whole percent and limited to 0 to 100; none for the first sample or when the uptime did not grow |
| result directory | the directory of one recording |
| result file | a file a recording writes into the result directory |
| failed recording | a recording whose `test.log` ends with the line `Recording failed: <cause>` |
| incomplete recording | a recording whose `test.log` does not say how it ended, because the program was ended by force or the power was lost |
| phase | a part of a scenario, named by its marker |
| KPI file | a text file or plot with values calculated from the files of a recording; the report and its charts are KPI files too |
| report | `report.md`, the summary of a recording for a first look |
| report part | one of: CPU load, available memory, swap, disk wait, process load, process memory with its growth and peak, change of memory with swap and heap, suspected leaks, each report chart, for a recording with a `top.txt` the output of `top`, for a startup recording the settling time and the processes of the startup |
| busiest output of top | the output of `top` in `top.txt` whose second list shows the lowest idle share; without an idle share, the last output with a second list |
| report chart | one of: CPU load over time, available memory over time, load of the processes, resident memory of the processes over time |
| report limit | a value of the section `limits` from which on a check of the report counts as exceeded; `settled_load_percent` stands there too and is no check: below it the load counts as settled |
| settling time | the first uptime from which on the counter load of every interval stays below `settled_load_percent` for at least 30 seconds; an interval of more than 30 seconds does not count as below |
| verdict | `Unhealthy`: the lowest available memory is below the critical limit; else `Needs attention`: another report limit is exceeded, or the device restarted during the recording; else `Unclear`: the recording failed or is incomplete, or CPU load or available memory could not be checked; else `Healthy` |
| restart during a recording | the uptime falls from one sample to the next in a CSV file, or the recording failed because the device had restarted while the connection was lost |
| finding | an exceeded report limit, a restart during the recording, a failed or incomplete recording, or the processes that use the most CPU time. Order of urgency: critical memory, restart, failed or incomplete recording, short memory, suspected leaks (highest growth first), high CPU load, disk wait, swap, processes with the most CPU time |
| suspected leak | a process whose resident memory rises as often, as much and as fast as the leak limits say, counted over at least 10 process samples from 120 seconds of uptime on |
| memory growth | resident memory (`rss`) of a process in its last process sample minus that in its first |
| peak memory | the highest resident memory (`rss`) of a process in a process sample; of equal ones the first |
| CPU load | 100 % minus the idle share, for the time between two CPU samples; waiting for the disk (`iowait`) counts as load |
| counter load | the share of the CPU time between two CPU samples in which the cores were not idle, by the counters of the `cpu` line of `/proc/stat`; `guest` and `guest_nice` are part of `user` and `nice`; for a phase, over all its intervals together; waiting for the disk (`iowait`) counts as load |
| unreliable CPU load | a CPU load that differs from the counter load of the same interval by more than 10 percentage points; intervals under 1 second do not count |
| CPU share | the part of the CPU time between two CPU samples that one counter of the `cpu` line except `idle`, `guest` and `guest_nice` grew by, in percent of all cores |
| used memory | `MemTotal` minus `MemFree` |
| really used memory | `MemTotal` minus `MemAvailable`; on a kernel without `MemAvailable`, minus `MemFree`, `Buffers` and `Cached`, plus `Shmem` |
| used swap | `SwapTotal` minus `SwapFree` |
| plotted sample | a CPU or memory sample from before the first restart of the device during the recording |
| process load | CPU time (`utime` + `stime`) a process used between the first and the last process sample that lists it, in percent of the time between them; 100 % is one core |
| startup window | the first 60 or the first 120 seconds of the device's uptime, both ends included |
| startup load | CPU time (`utime` + `stime`) a process used from its start to the last process sample of a startup window that lists it, in percent of the uptime of the last process sample of that window; 100 % is one core |
| process memory | `Total` added up over the libraries of a process |
| heap memory | the memory of the library `[heap]` of a process |
| anonymous memory | the memory of the library `[anonymous]` of a process |
| comparison | `comparison.md`, what got worse in a recording against an earlier one; it is no KPI file |
| program | all processes of one name; all whose name begins with `kworker/` are the program `kworker` |
| compared figure | one of: restart of the device, lowest available memory, mean CPU load, disk wait, swap growth, suspected leaks, CPU load of each program, memory of each program, settling time of two startup recordings; of two recordings that are not comparable, only the restart |
| comparison limit | a value of the section `comparison` |
| worse | a compared figure that changed for the worse by at least its comparison limits; for the restart, one that only the later recording has; for suspected leaks, a program that has one only in the later recording and whose growth exceeds that in the earlier one by at least the limit, or one that has one in both and whose growth exceeds the earlier one by more than the limit; for the settling time, the lowest value it can have later is at least the limit above the highest it can have had earlier |
| comparable recordings | two recordings of which none of these is true: only one is a startup recording; only one has a `top.txt`; only one holds process memory; the numbers of cores differ; the total memory differs by more than 5 %; the shorter lasted less than 90 % of the time of the longer; no compared figure is known in both but the restart |
| startup recording | a recording whose first sample has an uptime of at most 120 seconds |
| interrupt signal | SIGINT (Ctrl-C), SIGTERM or SIGHUP (closed terminal), unless it was ignored when the program started, as with `nohup` |
| host key | the key with which an SSH host proves who it is |
| known_hosts | the file `~/.ssh/known_hosts`, which records the host keys the user trusts |
| unknown SSH host | an SSH host for which known_hosts records no key |
| lost connection | the state after a device command over SSH or ADB that ended without a complete answer: the connection ended, the device cannot be reached, or a time limit passed |
| gap | the time from a lost connection to the next answer of the device |
| DLT recording | writing the DLT messages of the device to the DLT file during a recording |
| DLT message | a log message that the device's DLT daemon (Diagnostic Log and Trace) hands out |
| DLT connection | the connection of `dlt-receive` to the DLT daemon; it is lost when `dlt-receive` ends before the program ends it, also when the daemon refused it |
| DLT file | `Startup_Log.dlt` in the result directory |
