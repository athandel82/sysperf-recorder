//! The times of `/proc/uptime`.

use super::ProcDataError;

/// The seconds since the device started, of a text that starts with the content of
/// `/proc/uptime`.
///
/// # Errors
///
/// [`ProcDataError`] unless the first line has two numbers.
pub fn uptime(text: &str) -> Result<f64, ProcDataError> {
    uptime_and_idle(text).map(|(uptime, _)| uptime)
}

/// The two numbers of the first line: the uptime and the idle time summed over all cores.
pub(super) fn uptime_and_idle(text: &str) -> Result<(f64, f64), ProcDataError> {
    let first = text.lines().next().unwrap_or_default();
    let times: Vec<Option<f64>> = first
        .split_whitespace()
        .map(|word| word.parse().ok().filter(|time: &f64| time.is_finite()))
        .collect();
    let [Some(uptime), Some(idle)] = times[..] else {
        return Err(ProcDataError::new("the uptime and the idle time", first));
    };
    Ok((uptime, idle))
}
