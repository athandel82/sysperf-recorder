//! A fake `dlt-receive` program: a shell script that notes every call.

use std::fs;
use std::path::Path;

use sysperf_recorder::ConnectOptions;

use super::fake_program;

/// Receives a message, says so in `dlt.ready` and one more when it is told to end. Its trap is set
/// before anybody can know that it runs.
pub const RECEIVING: &str = "trap 'printf \" last\" >> \"$3\"; exit 0' TERM\n\
     printf first > \"$3\"\n\
     : > \"$here/dlt.ready\"\n\
     while :; do sleep 0.01; done";

/// `options` with a fake `dlt-receive` in `dir` that notes its arguments and then runs `body`, in
/// which `$here` is `dir`. Asked for its help it fails, as an old version may.
pub fn fake_dlt(dir: &Path, options: ConnectOptions, body: &str) -> ConnectOptions {
    let script = format!(
        "here='{}'\nif [ \"$1\" = -h ]; then exit 1; fi\n\
         echo \"$*\" >> \"$here/dlt.log\"\n{body}",
        dir.display()
    );
    ConnectOptions {
        dlt_receive: fake_program(dir, "dlt-receive", &script),
        ..options
    }
}

/// The arguments of every call but the one for the help.
pub fn calls(dir: &Path) -> Vec<String> {
    let log = fs::read_to_string(dir.join("dlt.log")).unwrap_or_default();
    log.lines().map(str::to_owned).collect()
}
