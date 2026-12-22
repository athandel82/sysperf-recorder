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
| CPU sample | `/proc/uptime` and the cpu lines of `/proc/stat`, read by one device command |
| memory sample | `/proc/meminfo`, read by the same device command as a CPU sample |
| process sample | a CPU sample and `/proc/[pid]/stat` of every process, read by one device command |
| snapshot | a process sample |
| sample | a CPU sample, a memory sample or a process sample |
| baseline | the first word of the device's `/etc/issue`, `unknown` without one |
| core | a `cpu<N>` line of `/proc/stat` |
| idle share | difference of the idle time divided by difference of the uptime and by the number of cores, between the CPU counters of two samples of one CSV file, rounded to a whole percent and limited to 0 to 100; none for the first sample or when the uptime did not grow |
| result directory | the directory of one recording |
| host key | the key with which an SSH host proves who it is |
| known_hosts | the file `~/.ssh/known_hosts`, which records the host keys the user trusts |
| unknown SSH host | an SSH host for which known_hosts records no key |
