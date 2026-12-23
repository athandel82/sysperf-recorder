//! A fake `adb` program: a shell script that notes every call.

use std::fs;
use std::path::Path;

use sysperf_recorder::ConnectOptions;

use super::fake_program;

/// Runs the device command on this machine, as a device shell would.
pub const HEALTHY: &str = "exec sh -c \"$command\"";

/// The default options, except for the `adb` program: a script in `dir` that notes its arguments
/// and then runs `body`, in which `$command` is the text after `shell`.
pub fn fake_adb(dir: &Path, body: &str) -> ConnectOptions {
    let log = dir.join("adb.log");
    // Arguments end with a NUL byte and calls with a record separator: a command has several lines.
    let script = format!(
        "{{ printf '%s\\0' \"$@\"; printf '\\036'; }} >> '{1}'\n\
         for word; do\n\
         if [ \"$word\" = forward ]; then\n\
         if [ -e '{0}/no-forward' ]; then echo 'adb: no forward' >&2; exit 1; fi\n\
         if [ -e '{0}/hold-forward' ]; then : > '{0}/forwarding'; while [ -e '{0}/hold-forward' ]; do sleep 0.01; done; fi\n\
         exit 0\n\
         fi\n\
         done\n\
         while [ \"$1\" != shell ]; do shift; done\n\
         command=$2\n\
         {body}",
        dir.display(),
        log.display()
    );
    ConnectOptions {
        adb: fake_program(dir, "adb", &script),
        ..ConnectOptions::default()
    }
}

/// The arguments of every call of the fake `adb` in `dir`, in order; none before the first call.
pub fn calls(dir: &Path) -> Vec<Vec<String>> {
    let log = fs::read_to_string(dir.join("adb.log")).unwrap_or_default();
    log.split_terminator('\u{1e}')
        .map(|call| call.split_terminator('\0').map(str::to_owned).collect())
        .collect()
}
