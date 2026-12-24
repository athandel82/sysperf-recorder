//! Runs a command of the program on a tree of a device's files, as the fake devices do.

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Runs `command` with `<shell> -c` in `tree`, its paths to the device made relative, with only
/// `PATH=<path>` in the environment and no standard input. `None`: the text is refused by
/// [`confined`] and not run.
///
/// # Panics
///
/// When `shell` is empty or cannot be run.
pub fn run(shell: &[&OsStr], path: &Path, tree: &Path, command: &str) -> Option<Output> {
    let mut text = command.to_owned();
    for device_path in ["/proc/", "/etc/issue", "/data/"] {
        text = text.replace(device_path, &device_path[1..]);
    }
    if !confined(&text) {
        return None;
    }
    let (program, args) = shell.split_first().expect("a shell");
    let output = Command::new(program)
        .args(args)
        .arg("-c")
        .arg(&text)
        .current_dir(tree)
        .env_clear()
        .env("PATH", path)
        .stdin(Stdio::null())
        .output()
        .expect("sh runs");
    Some(output)
}

/// Whether `command`, run with a tree of the model as current directory, stays in it: it names no
/// path outside and finds no program but those of its `PATH`.
///
/// A check of the text, not a sandbox: it refuses every construct the program does not use that
/// could build a path or find a program.
pub fn confined(command: &str) -> bool {
    let bare: String = command
        .chars()
        .filter(|c| !matches!(c, '\'' | '"'))
        .collect();
    // `~` is a home directory, a backslash hides a character, a dot pattern matches `..`.
    if command.contains(['\\', '`', '~'])
        || ["..", ".*", ".?", ".["].iter().any(|s| bare.contains(s))
    {
        return false;
    }
    // Builtins that leave the tree, its `PATH` or this process.
    let words = bare.split(|c: char| c.is_whitespace() || ";&|(){}<>=!".contains(c));
    if words
        .into_iter()
        .any(|word| ["cd", "command", "eval", "exec", "kill"].contains(&word))
    {
        return false;
    }
    // Only the two expansions of the program: any other may be empty and leave a `/` in front.
    let expansions_known = bare.match_indices('$').all(|(at, _)| {
        let rest = &bare[at + 1..];
        rest.starts_with('?')
            || rest.strip_prefix("pid").is_some_and(|after| {
                after.is_empty()
                    || after.starts_with([' ', ';'])
                    || (after.starts_with('/') && bare[..at].ends_with("proc/"))
            })
    });
    if !expansions_known {
        return false;
    }
    let mut left = command.to_owned();
    let mut from = 0;
    while let Some(found) = left[from..].find("/dev/null") {
        let at = from + found;
        let end = at + "/dev/null".len();
        let opens = left[..at]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || "=<>".contains(c));
        let closes = left[end..]
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || ";&|)".contains(c));
        if opens && closes {
            left.replace_range(at..end, " ");
            from = at;
        } else {
            from = end;
        }
    }
    let mut previous = None;
    left.chars().all(|c| {
        let starts_a_path = c == '/'
            && previous.is_none_or(|p: char| !(p.is_ascii_alphanumeric() || "_.-*]".contains(p)));
        previous = Some(c);
        !starts_a_path
    })
}
