//! A fake device that answers from a sample folder: a tree of a device's own files for each of two
//! or three moments, and the outputs of its `top`.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use sysperf_recorder::{ConnectionError, DeviceConnection};

use crate::file_tree;
use crate::support::fake_program;

/// The names of the programs the commands need beside the shell's own.
const PROGRAMS: [&str; 2] = ["cat", "grep"];

/// The number of moments of the sample: its folders `1`, `2`, ...
pub fn moments(sample: &Path) -> usize {
    (1..)
        .take_while(|number: &usize| sample.join(number.to_string()).is_dir())
        .count()
}

/// The BusyBox of `SAMPLE_BUSYBOX`, if that is set.
pub fn busybox() -> Option<PathBuf> {
    env::var_os("SAMPLE_BUSYBOX")
        .map(|file| fs::canonicalize(file).expect("the BusyBox of SAMPLE_BUSYBOX"))
}

/// Runs each command text on the tree of the present moment; `top` answers with a file of the
/// sample. The present moment is the first until the second CPU sample is asked for; each further
/// CPU sample moves on by one, up to the last.
pub struct SampleDevice {
    sample: PathBuf,
    top: String,
    shell: Vec<OsString>,
    path: PathBuf,
    cpu_samples: usize,
}

impl SampleDevice {
    /// A device with the files of `sample` whose `top` prints the content of `top_file`. Its
    /// programs are wrappers in `bin`, a folder of the test's own; with `SAMPLE_BUSYBOX` set to a
    /// BusyBox, the wrappers and the shell are that BusyBox.
    pub fn new(sample: &Path, top_file: &Path, bin: &Path) -> Self {
        let busybox = busybox();
        let shell = match &busybox {
            Some(busybox) => vec![busybox.clone().into_os_string(), "sh".into()],
            None => vec!["/bin/sh".into()],
        };
        let path = env::var_os("PATH").expect("a PATH");
        for name in PROGRAMS {
            let body = match &busybox {
                Some(busybox) => format!("exec '{}' {name} \"$@\"", busybox.display()),
                None => {
                    let found = env::split_paths(&path)
                        .map(|folder| folder.join(name))
                        .find(|file| file.is_absolute() && file.is_file())
                        .unwrap_or_else(|| panic!("no program {name}"));
                    format!("exec '{}' \"$@\"", found.display())
                }
            };
            fake_program(bin, name, &body);
        }
        Self {
            sample: sample.to_owned(),
            top: fs::read_to_string(top_file).expect("a file of top"),
            shell,
            path: bin.join("bin"),
            cpu_samples: 0,
        }
    }
}

impl DeviceConnection for SampleDevice {
    fn execute(&mut self, command: &str) -> Result<String, ConnectionError> {
        if command == "top -b -n 2 -d 3" {
            return Ok(self.top.clone());
        }
        if command.contains("/proc/meminfo") {
            self.cpu_samples += 1;
        }
        let moment = self.cpu_samples.clamp(1, moments(&self.sample));
        let tree = self.sample.join(moment.to_string());
        let shell: Vec<_> = self.shell.iter().map(OsString::as_os_str).collect();
        let output = file_tree::run(&shell, &self.path, &tree, command)
            .unwrap_or_else(|| panic!("refused: {command}"));
        assert!(
            output.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}
