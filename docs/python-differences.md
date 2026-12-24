# Differences from the Python tool `perf_capture`

This list compares what a tester sees: commands, options, configuration, messages, files, values and what runs on the device. It covers the
whole Python tool: its commands `test`, `summary`, `list` and `capture`, the five scenarios, its separate summary script and its library. SSH was tested only against a server inside the test process, ADB only against a fake `adb` program, neither against a real device. `startup` was tested only against fake devices; no real device was restarted. DLT recording was tested only against a fake `dlt-receive`.

| Difference | Reason |
|---|---|
| There is no Python library: no `import perf` with functions such as `init`, `execute_command`, `record_marker` or `get_file` | scripts run the program instead. Markers, device commands and file transfers of their own during a recording are not possible |
| The scenarios are built in and started only with `test` | each has the phases that the KPI files expect; Python can also run `base_load` and `short` as scripts, with other default names (`BASELOAD_IDLE`, `BASE_LOAD_SHORT_TEST`), and its `test` runs any script added beside them |
| The commands `list` and `capture` are not offered | `test --help` lists the scenarios; in Python `capture` only says that it is not implemented |
| `compare` says what got worse in a recording against an earlier one | Python compares nothing |
| `--version` prints the version | Python writes its version only to `test.log` |
| The machine the program runs on can be recorded (`host.connection: local`) | recording it needs no network login |
| `host.connection` accepts `ssh`, `adb` and `local` | `local` is new; any other value is refused, as in Python |
| ADB devices are reached through the `adb` program, not its server protocol | no protocol to maintain; `adb` starts its own server |
| With several ADB devices and no `host.serial` the recording fails | Python takes the first one silently |
| The end of a command over ADB is checked: the device's shell reports the exit status in the output | before Android 7 `adb shell` always exits with 0, and a lost device must not look like a complete answer |
| `host.username` is mandatory for SSH | Python logs in with an empty user name, which fails without naming the missing setting |
| The configuration needs the section `host` | Python then tries `localhost` over SSH with an empty user name, which fails without naming the missing section |
| `host.port` must be a number from 1 to 65535, which is checked before connecting | Python fails without naming the setting |
| An empty `host.name`, `host.serial` or `result_dir` is an error | the message names the setting; an empty `result_dir` would put the results into the current directory |
| A key without a value counts as left out | Python uses its default only when the key is absent |
| A host key is checked against `~/.ssh/known_hosts`; an unknown one is refused unless `host.accept_new_host_key` is `true`, a changed one always | Python accepts every key silently, so the password can go to another machine |
| The password is tried first, then the key files | the configured way first; Python tries keys first, with the same result |
| Without `host.password` no password is tried; an empty one is configured as `""` | Python then tries an empty one, which nobody asked for |
| No SSH agent, no encrypted key files, no key certificates, no keyboard-interactive login, no key files in `~/ssh` | the configuration has a password; simplest way that works. Python also looks in `~/ssh`, which its SSH library means for Windows |
| An SSH server cannot be reached that offers only SHA-1 or NIST curve (`ecdh-sha2-nistp256`, `-nistp384`, `-nistp521`) key exchange, or only CBC or AES-128-GCM encryption, nor one with only SHA-1 or MD5 message authentication, unless it offers ChaCha20-Poly1305 or AES-256-GCM, which need none | SHA-1, MD5 and CBC are outdated; the NIST curves and AES-128-GCM are not among the defaults of the SSH library used here. Python accepts all of these, but SHA-1 key exchange only with an older version of its SSH library |
| Commands run without a terminal | with Python's terminal, error messages mix with the values |
| Connecting and logging in may take 20 s, a command 30 s, over SSH, ADB and locally | Python allows 10 s for the TCP connection and its library's own times for the login, and waits for a command forever |
| A command that ends with another exit status than 0 or without one, or whose output is cut off, is an error; without one, over SSH and ADB, it is first repeated during a recording (see the reconnect row) | a cut-off answer would be recorded as a value |
| The default configuration file is `config.yaml` in the current directory | the Python default lies inside its source tree and does not exist there; an installed program has none |
| The file given with `--config` is read | Python accepts the option and ignores it |
| Unknown configuration keys and keys given twice are refused | Python ignores a misspelt key silently and takes the last of two |
| A failed command, a failed recording included, exits with 1 and one line on standard error | Python logs most failures and exits with 0 |
| Wrong arguments, an unknown scenario and a missing command exit with 2 | the usual status for wrong use; Python exits with 1 for an unknown scenario and a missing command |
| When the device cannot be reached, or a CSV file or `test.log` cannot be created, no result directory stays | Python creates it before it connects and goes on recording nothing |
| `-t 0` is refused as a wrong argument | such a recording would hold nothing |
| A recording name that is empty or holds `/` is refused | it would not name one directory; Python makes nested directories of it, and takes the scenario name for an empty one |
| `test` prints the path of the result directory | its name holds the start time; Python does not print it |
| CPU and memory samples are taken at 0, 4, 8 … seconds of the recording time, which ends after the given time | Python rounds the time down to a multiple of 20 s and adds 5 s |
| A sample that fails other than by a lost connection ends the recording with an error; the rows written stay | a gap would look like an idle device |
| After a lost connection the program connects again for up to 300 s, repeats the command and states the gap in `test.log`; a device that restarted meanwhile ends the recording. `host.reconnect: false` switches this off | over SSH Python never reconnects during a recording and records nothing more; over ADB it goes on when the device is back, and only its log tells of the failed samples |
| An interrupted recording (Ctrl-C, SIGTERM, closed terminal) ends with an error and says so in `test.log`, with the signal | it must not be taken for a complete one |
| A row that cannot be written completely is removed | half a number would be read as a value |
| When the rows of a process cannot all be written to `sysSmaps.csv`, none of them stays | the sum over the others would be read as the memory of the process |
| A result file that is missing at the end of a recording is an error | automation would report a recording that does not exist |
| An existing result directory is an error | two recordings must not mix |
| `idle_proc` is divided by the number of cores, limited to 0–100 and empty in the first row | Python gives values such as a load of -1824 %, and its first value is the average since boot |
| `sysMem.csv` is filled by field name; a field the kernel lacks is empty | Python fills by position, so newer kernels shift values under wrong names (memory use of -131 %) |
| `Unknown_1` to `Unknown_20` are always empty, and kernel fields without a column are not recorded | a column then means the same on every kernel |
| The lines of `test.log` have texts of their own and no module name: program version, recording name, device, markers, warnings and the outcome | Python also logs each step of connecting, measuring and summarising, but not whether the recording was good |
| Commands run on the device and their output are not in `test.log` | Python logs those of a scenario, such as `cat /etc/issue` and `top`; the output of `top` has a file of its own, `top.txt` |
| `test.log` states when samples were skipped | a gap would otherwise have no visible cause |
| A failing command that reads `/etc/issue` ends the recording | Python records the baseline as `unknown` then, which hides a broken connection |
| The baseline is the first word of `/etc/issue`, and `unknown` without one | Python gives `unknown` when the first line is empty, and `cat:` when the file is missing |
| `short` records for 40 seconds | Python's module says 40 s, but its command always passes 360 |
| No waits of 5 seconds before and after the recording time | they only lengthen the recording |
| Process samples of the recording time are taken at 10, 30, 50 … seconds | the middle of each 20 s; Python takes them there too, after its wait of 5 s |
| `host_time` is the time before a sample is read | Python takes the time after it, which is later by as long as the device needs |
| `comm` is the process name without the kernel's parentheses, names with spaces included | the parentheses only delimit the name; Python splits at spaces and shifts the fields |
| A `;` or a control character in a field is written as `_` | it would shift the fields or break the row |
| A process line that is not understood is skipped and counted in `test.log`; no understood line at all fails the sample | a program can put a line break into its name, which must not end a recording |
| Fields that an old kernel lacks at the end of a process line are empty | Python leaves out every process with fewer than 44 fields |
| `idle_proc` of the first process sample is empty | there is no earlier sample to compare with |
| `ProcName` of `sysSmaps.csv` is the process name, empty if the process sample lists the ID under two names | Python writes `proc_<pid>` |
| `Library` is the file name without ` (deleted)`; `[heap]`, `[stack]` and the like stay; only memory without a name is `[anonymous]` | Python takes the last word of the line, so a deleted file and a name without `/` (such as `anon_inode:[perf_event]`) became `[anonymous]`, and `[anon:dalvik-/system/x.art]` became `x.art]` |
| Mappings that cannot be read (`---p`, `--xp`) count for their own library | Python books their sizes on the previous one |
| `KernelPageSize` and `MMUPageSize` hold the largest value of the mappings of a library | a sum of page sizes means nothing |
| `Total` is `Rss` + `Swap` | Python adds page sizes, `Size`, `Rss` and `Pss`, which counts the same memory several times |
| A row of `sysSmaps.csv` has the 29 fields of its header | Python writes one more, so every value is shifted |
| A size that no mapping of the library has is empty | Python writes 0, which looks like a measurement |
| `test.log` says how many processes have unreadable memory | Python leaves them out silently |
| A process that ends while its memory is read has no row in `sysSmaps.csv` for that snapshot | Python writes the part it has read, which looks like the whole |
| One device command reads the memory of 20 processes | Python reads all with one command, which can take longer than the 30 s a command may take here |
| Kernel threads and zombies are not asked for their memory | they have none of their own |
| `idle_proc` of `sysSmaps.csv` is the idle share since the previous snapshot, empty in the first | Python gives the average since boot, not divided by the number of cores |
| In a snapshot the process sample is taken before the process memory sample | the memory rows need its names; Python's `Test_Start` reads the memory first |
| The rows of a process memory sample have the `host_time`, `uptime` and `idle` of the process sample in their snapshot | the two belong together; Python reads the uptime again |
| `test` writes the KPI files after `startup` too | Python calls `deinit(False)` there and writes none; the startup KPIs are what such a recording is made for |
| `summary` and `test` also write `report.md`, with a verdict, findings and tables; `summary -c` sets its limits | Python gives no verdict |
| A failed recording is not summarised by `test`; `summary` does it on request | the error of the recording is the message that counts |
| A summary that fails after a successful recording makes `test` exit with 1 | automation expects the KPI files |
| `summary` of a failed or incomplete recording says so in a note | Python says nothing, and the KPIs of a part of the test look like those of the whole |
| KPI files of an earlier summary that are not written again are removed | Python leaves them, and old values look like new ones |
| The CPU load of a KPI file is 100 minus `idle_proc`, which is divided by the number of cores | Python's idle share gives values such as -1824 % |
| The mean CPU load is weighted by the length of the intervals | a skipped sample makes an interval longer, which must count for the time it covers |
| `CpuLoad2.mean` counts `nice` and `steal` | both are CPU time that is not idle |
| `CpuLoad2.mean` is the load over all ticks of the phase together | Python takes the mean of the percentages of the intervals, in which a short interval counts as much as a long one |
| An interval in which the uptime (`CpuLoad`) or the counters (`CpuLoad2`) did not grow is left out | the device restarted, so the interval measures nothing |
| Really used memory is `MemTotal` − `MemAvailable`, on an old kernel without it `MemTotal` − (`MemFree` + `Buffers` + `Cached` − `Shmem`) | Python counts shared memory, which cannot be dropped, as available |
| `MemTotal(MB)` is the mean over the rows; Python takes the first row | the columns of a row then fit together |
| The KPI files have no row numbers and two decimals | the row number means nothing |
| The `KPI_MemoryTop` files have one line of column names | Python writes `ProcId` and `ProcName` in a second line |
| Recordings of the Python tool are refused | its `sysMem.csv` is filled by position and its `idle_proc` is not divided by the cores; neither can be repaired |
| A last CSV row without its line break is left out | the recording ended while it was written; Python reads half a number as a value |
| An unreadable row other than that, or a missing or unreadable file, is an error with exit status 1, and no KPI file is written or changed | Python logs most of it and writes the other files, and takes a row that is too short without a sign |
| A CSV file without a sample costs only its own KPI files, with a note; only without any sample does the summary fail | a recording that failed early still has values |
| `summary` prints the path of each KPI file | the tester need not search for them |
| `CPU_%` of `KPI_ProcTop.txt` is in percent of one core, with 100 clock ticks per second | Python divides ticks by seconds without the tick rate, which is 100 times too high |
| A process is its ID and start time, listed under its last name | Python groups by ID and name, so a reused ID gives a nonsense difference and a renamed process two rows |
| A process whose uptime did not grow between its first and last sample, or whose counters fell, is not listed | the device restarted, so there is nothing to measure |
| Processes of equal load are listed by their ID | the order is then the same on every run |
| The snapshots of the memory files are the first and the last of the recording; a process that one does not hold is `NaN` there and in `Delta` | Python takes the snapshots in which the process appears, so a new process shows a change of 0 |
| With only one snapshot, `End` and `Delta` are `NaN` | a failed recording has no change to show |
| `KPI_MemoryTop_Total.txt` holds the sum over all libraries of the process | Python compares the first library of the first snapshot with the last library of the last one |
| In the heap and anonymous memory files, a process without that memory in a first or last snapshot that holds it has 0 there | Python takes the first and the last snapshot in which the process has such memory, so memory seen in one snapshot only shows a change of 0 |
| An empty `Total` or `Anonymous` makes the value of that process and snapshot `NaN` | a sum without the missing part would be too small |
| A process, startup or memory file without a process to list holds only its column names | Python writes no file then, or leaves an old one |
| White space in a process name is `_` in the KPI files, an empty name `-` | the columns of the text table would shift |
| The window of a `KPI_StartupTop` file is the first 60 or 120 seconds of the device's uptime, up to its first restart in the recording | startup means boot; Python counts from the first sample |
| The startup files list the processes with the highest startup load, ordered by it | Python lists the 20 youngest at a sample, whatever they used, which hides the busy ones |
| Processes without CPU time are not in the startup files | they do not make the startup slow |
| A process of a startup file is its ID and start time, listed under its last name within the window | as in `KPI_ProcTop.txt`, the system reuses IDs |
| The startup files have the columns `CPU_%`, `TotalTime_Ticks` and `Uptime_Seconds` in addition | they say what was used, and how far into the window the values reach |
| `Age_Seconds` of a startup file is never below 0 | the uptime is read before the processes, so a process can seem to start after it |
| A startup file is not written without a process sample in its window | it would hold nothing about the startup |
| `-r/--relative` of the command `summary`, and `-r/--relative` and `-a/--absolute` of Python's separate summary script, are not offered: the time of a plot is always since its first sample, the uptime is a column of its values | the Python tool uses the uptime for `summary`; one rule for both commands |
| The choice of generators (`--generators`, `--list-generators`) and `-v` of Python's separate summary script are not offered | `summary` writes every file there is data for in a fraction of a second |
| The CPU plot is a stack of steps, each interval as wide as its time | Python joins the samples by slanted lines, which shows values that were never measured |
| The first CPU sample has no value | Python starts at an invented 0, and at a load of 100 % in the text file |
| The CPU plot and `CpuLoad2.txt` hold `steal` | it is CPU time that is not idle |
| All seven CPU shares are in the legend, also those without load | the legend is then the same for every recording |
| The plots have titles and axis names of their own; without swap the title says `Swap: none reported` | Python writes `No Swap Available` into the plot |
| Really used memory of `Memory.png` and `Memory.txt` is that of `KPI_MemoryUsage.txt` | one meaning of a value in all files |
| `CpuLoad2.txt` and `Memory.txt` are plain tables with `Uptime_Seconds` in addition, without the block of averages, ranges and explanations above | they can be read like the KPI files; the average of a single CPU share and the range of the used memory are not given |
| A field the kernel lacks is `NaN` in `Memory.txt` | 0 would look like a measurement |
| The plots and their values end where the device restarts, with a note | the uptime starts again, so the times would overlap |
| The plots have 1200 × 800 and 1200 × 1000 pixels, the legend right of the axes and colours of their own | the legend hides no data, and neighbouring colours differ for colour-blind readers too |
| The `-m/--memory` option is not offered | it has no effect in Python |
| One connection reads the samples in turn, so a slow process sample can delay or skip CPU samples | Python uses a second thread |
| `top_compare` and `fsread_stress` record; what they do on the device runs in turn with the samples | in Python both fail to import, so their intent is ported; Python takes the samples in a second thread |
| `startup` runs | in Python it fails to import too, so its intent is ported |
| `top_compare` runs `top -b -n 2 -d 3` after each CPU sample | Python runs one `top -n 2 -d <time>`, which would block the only connection and pass its time limit; one output per row can be compared |
| The output of `top` goes to `top.txt`, each after the time of its CPU sample | Python writes it into `test.log`, where it hides the log |
| `fsread_stress` reads the file until the next sample is due, for the recording time set with `-t` | Python reads it 200 times, however long that takes |
| The file is given with `--file` | Python has the path of one product built in |
| The file is read in blocks of 1 MiB | Python reads 512 bytes at a time, which loads the CPU with system calls instead of the storage |
| `fsread_stress` fails when it has no right to drop the page cache | Python goes on, and the file comes from memory |
| One read may take 30 s and is tried once more over SSH and ADB, else the recording fails | the time limit of every command ends a hanging device; Python waits forever |
| `top_compare` and `fsread_stress` have the phases and snapshots of `base_load` | every KPI file then means the same; Python has one marker (`Top_Compare`, `FsRead_Stress`), two process samples and no process memory |
| Their default recording names are `TOP_COMPARE` and `FSREAD_STRESS`, the default time 360 s | the scenario name in capitals; Python uses `BASE_LOAD_IDLE_FSREAD_STRESS` |
| `startup` waits until the uptime shows that the device has restarted, at most 300 s, and fails if it does not | Python waits a fixed 60 s and does not check, so it can record a device that kept running |
| The recording of `startup` starts when the device answers | Python starts it 60 s after `reboot`, so what happens before is in no recording |
| `startup` has the phases `Test_Start`, `Test_Main` and `Test_End` | Python marks its rows `Initial`, or `smaps` with `-m` |
| `startup` checks the recording name and the place of the results before the restart | a wrong name must not cost a restart |
| `startup` over a local connection restarts nothing, says so and records at once | the program would end with the machine |
| `startup` takes CPU, memory and process samples and writes `testinfo.yaml`, like every scenario | Python takes only process memory there; its other CSV files hold only their column names, so it has no KPI of the startup |
| `startup` leaves the process memory out of `Test_Start` | reading it takes seconds on a starting device and would slow the startup; the memory KPI files then have one snapshot |
| DLT messages are recorded only with `--dlt` | else every startup would need `dlt-receive` on the tester's machine and a DLT daemon on the device |
| A `dlt-receive` that cannot be run is an error before the restart | Python restarts the device and records without it |
| A `dlt-receive` that cannot connect is started again; a lost connection and a recording without a message are errors | Python starts it once and does not look |
| `dlt-receive` is ended with SIGTERM | Python sends SIGKILL, which can cut the file |
| A forwarded port is not taken from another one, and is removed at the end | Python replaces it and leaves it, so a later recording of `localhost` reads another device |
| DLT recording starts as soon as the device has restarted | Python starts it 60 s after the reboot |
| DLT recording goes on through `Test_End` | Python ends it before its last memory snapshot |
| The DLT file is not analysed | Python's script hands it to `perf_from_dlt`, which its source does not contain |
| `startup -i` is not offered: `/proc/config.gz` and ten command outputs beside the log. Of these `/etc/issue`, `/proc/meminfo` and the process list are recorded; disk space, network settings, the kernel configuration and the CPU frequency settings (`/sys/devices/system/cpu/cpu*/cpufreq/*`) are recorded nowhere | no scenario, KPI or summary reads them, and one `ssh` or `adb shell` call gets them |
| `startup -m` (process memory and disk space 50 seconds into the recording time) is not offered | reading the memory would slow the startup; `Test_End` always holds the process memory unless `--no-memory` is given; the disk space is not recorded |
| Files are neither uploaded nor downloaded | no scenario needs it |
| `summary` writes no `KPI_DLT_*.txt` | in Python they hold only the name of the file |
| Counters are written as the kernel prints them (`42`, not `42.0`), `uptime` and `idle` with two decimals | same values |
| Counters an old kernel lacks are empty fields, counters beyond `guest_nice` are ignored | every row fits its header |
