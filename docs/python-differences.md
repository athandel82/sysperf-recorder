# Differences from the Python tool `perf_capture`

This list covers the functions ported so far: the `test` command with `base_load`, the configuration file and the CPU
recording.

| Difference | Reason |
|---|---|
| The machine the program runs on can be recorded (`host.connection: local`) | recording it needs no network login |
| `host.connection` is mandatory and only `local` is accepted so far | nothing is accepted that does not work |
| The default configuration file is `config.yaml` in the current directory | the Python default lies inside its source tree and does not exist there; an installed program has none |
| The file given with `--config` is read | Python accepts the option and ignores it |
| Unknown configuration keys are rejected | Python ignores a misspelt key silently |
| A failed command, a failed recording included, exits with 1 and one line on standard error | Python logs most failures and exits with 0 |
| `-t 0` is refused as a wrong argument | such a recording would hold nothing |
| Samples are taken at 0, 4, 8 … seconds and the recording ends after the recording time | Python rounds the time to multiples of 20 s and adds 10 s |
| A failed sample ends the recording with an error; the rows written stay | a gap would look like an idle device |
| An existing result directory is an error | two recordings must not mix |
| `idle_proc` is divided by the number of cores, limited to 0–100 and empty in the first row | Python gives values such as a load of -1824 %, and its first value is the average since boot |
| Counters are written as the kernel prints them (`42`, not `42.0`) | same value |
| Counters an old kernel lacks are empty fields, counters beyond `guest_nice` are ignored | every row fits its header |
