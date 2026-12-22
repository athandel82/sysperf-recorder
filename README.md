# sysperf-recorder

Records performance data of Linux devices. Successor of the Python tool `perf_capture`, in development.

What works today: the scenarios `base_load` and `short` record the **CPU counters, the memory and the processes**, of **the machine the program runs on** or
of **a device reached over SSH**. Detailed memory maps per process, ADB devices and summaries are not there yet.

## Use

Write a `config.yaml`:

```yaml
host:
  connection: ssh        # ssh (default) or local, the machine the program runs on
  name: 192.168.0.10     # host name or address, default localhost
  port: 22               # default 22
  username: root         # mandatory for ssh
  password: secret       # optional; without it only key files are tried
result_dir: ./result/    # optional; relative to the current directory
```

With `connection: local` the other keys of `host` may stay in the file; they are not used.

Record:

```sh
cargo run --release -- test base_load -n IDLE -t 60
```

| Scenario | Recording time without `-t` |
|---|---|
| `base_load` | 360 seconds |
| `short` | 40 seconds |

Both do nothing on the device and record it in three phases, named in the column `marker`:

1. `Test_Start`: one process sample before the recording time.
2. `Test_Main`: the recording time, with CPU and memory samples every 4 seconds and process samples after 10 seconds
   and then every 20.
3. `Test_End`: one process sample after the recording time.

Samples are read one after the other. A slow one delays the next, and times that pass meanwhile are skipped and counted
in `test.log`. After a failure there is no `Test_End`.

| Option | Meaning | Default |
|---|---|---|
| `-n`, `--name` | recording name | the scenario name in capitals |
| `-t`, `--time` | recording time in seconds, at least 1 | 360, for `short` 40 |
| `-c`, `--config` | configuration file | `config.yaml` in the current directory |

## SSH

**Login:** the password first, then the key files `id_ed25519`, `id_ecdsa` and `id_rsa` in `~/.ssh`. Encrypted key files,
an SSH agent and keyboard-interactive login are not supported.

**Host key:** the program connects only to a host whose key is in `~/.ssh/known_hosts`.

- *Unknown host:* the error shows the key's fingerprint. Compare it with the one the device shows
  (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`), then log in once with `ssh`, or set
  `host.accept_new_host_key: true` to have the program record keys of unknown hosts itself.
- *Changed key:* always refused, also with that setting. If the device got a new key, for example after flashing, remove
  the old one with `ssh-keygen -R <name>`, or `ssh-keygen -R '[<name>]:<port>'` for a port other than 22.

`/etc/ssh/ssh_known_hosts` is not read. Lines of `known_hosts` with `@revoked`, `@cert-authority`, the patterns `*`, `?`
and `!`, an upper-case host name, tabs or repeated spaces are not evaluated; while `accept_new_host_key` is set, such a
line is an error for a host without a recorded key.

**Time limits:** 20 seconds for connecting and logging in, 30 seconds for each command on the device.

**Old devices:** a server that offers only SHA-1 key exchange or SHA-1 message authentication cannot be reached.

## Result

Each recording gets the new directory `<result_dir>/<YYYYmmddHHMMSS>_<name>` (local time); its path is printed when
the recording ends, after a failure too. It holds:

| File | Content |
|---|---|
| `sysStat.csv` | CPU counters, one row every 4 seconds |
| `sysMem.csv` | memory, one row every 4 seconds |
| `sysProc.csv` | processes, one row per process and process sample |
| `testinfo.yaml` | `baseline` (first word of the device's `/etc/issue`, `unknown` without one), `test_name`, `test_id` (start time) |
| `test.log` | what was recorded, from which device, and how it ended |

In the CSV files fields are separated by `;` (a `;` or control character inside a value is written as `_`), and all start
with these columns:

| Column | Meaning |
|---|---|
| `host_time` | local time `HH:MM:SS` of the sample |
| `marker` | phase of the scenario (`Test_Start`, `Test_Main`, `Test_End`) |
| `uptime`, `idle` (third and fourth column) | seconds since start, and seconds idle summed over all cores (`/proc/uptime`) |
| `idle_proc` | percent of the time the cores were idle since the previous sample in that file; empty in the first sample |

`sysStat.csv` goes on with `user` to `guest_nice`, the counters of the `cpu` line of `/proc/stat` in clock ticks.

`sysMem.csv` goes on with the values of `/proc/meminfo` in kB, each column holding the field of that name (`MemTotal`,
`MemFree`, `MemAvailable`, ...). `Active_anon`, `Inactive_anon`, `Active_file` and `Inactive_file` are the kernel's
`Active(anon)`, `Inactive(anon)`, `Active(file)` and `Inactive(file)`. `Unknown_1` to `Unknown_20` are always empty.
Kernel fields without a column are not recorded.

`sysProc.csv` goes on with the fields of `/proc/[pid]/stat`, in the order and with the names and units of
[proc(5)](https://man7.org/linux/man-pages/man5/proc_pid_stat.5.html): CPU times such as `utime` and `stime` are in clock
ticks, `vsize` is in bytes and `rss` in pages. `comm` is the process name without parentheses. Processes that the
device hides from the user, for example through the mount option `hidepid`, are not listed.

A value the kernel does not provide is an empty field.

### `test.log`

Each line is `<YYYY-mm-dd HH:MM:SS> <level> <message>`, the level (`INFO`, `WARNING` or `ERROR`) padded to 8 characters:
the program version, the recording name, the device (`this machine`, or `<user>@<address>` for SSH; the password is never
written), each marker, a warning when a slow device made samples be skipped or process lines were not understood, and at
the end `Recording ended` or
`Recording failed: <cause>`.

## Exit status

| Code | Meaning |
|---|---|
| 0 | the recording succeeded |
| 1 | it failed; the cause is one line on standard error, and rows already written are kept |
| 2 | wrong arguments |

## Documentation

- [Differences from the Python tool](docs/python-differences.md)
- [Features](docs/features.md)
- [Glossary](docs/glossary.md)

For developers:

- [Architecture](docs/architecture.md), with one card per component
- [Test strategy](docs/test-strategy.md)

## License

MIT, see [LICENSE](LICENSE).
