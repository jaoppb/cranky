//! Retention: of the daily stats files only the newest 30 stay, today's among them.
use super::files::{NAME_END, NAME_START, day_file_name};
use cranky_time::UtcDate;
use std::fs;
use std::path::Path;

/// How many daily files stay in the directory, today's one included.
const KEPT: usize = 30;

/// Deletes all but the newest 30 `stats-YYYY-MM-DD.jsonl` files of `directory` by the date in
/// the name, today's counting as one of them whether it is on disk or not.
///
/// Only a regular file whose whole name has that form is ever a candidate: a symlink, a
/// directory, `stats-notes.jsonl` and the logs beside the stats are left alone. Modification
/// times are never read. A failed delete does not stop the others.
///
/// # Errors
///
/// The first thing that failed, as text, when the directory cannot be read or a file cannot be
/// deleted.
pub(super) fn prune(directory: &Path, today: UtcDate) -> Result<(), String> {
    let today = today.to_string();
    let mut dates = dated_files(directory)?;
    dates.retain(|date| *date != today);
    dates.sort_unstable_by(|left, right| right.cmp(left));
    let mut first_failure = None;
    for date in dates.iter().skip(KEPT.saturating_sub(1)) {
        if let Err(failure) = delete(directory, date) {
            first_failure.get_or_insert(failure);
        }
    }
    first_failure.map_or(Ok(()), Err)
}

/// The `YYYY-MM-DD` of every regular file of `directory` named after a day.
fn dated_files(directory: &Path) -> Result<Vec<String>, String> {
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("cannot read {}: {error}", directory.display()))?;
    Ok(entries
        .filter_map(Result::ok)
        // `DirEntry::file_type` does not follow a symlink.
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| date_in_name(&name))
        .collect())
}

/// The date in `name` when the whole name is `stats-YYYY-MM-DD.jsonl`, month 01 to 12 and day 01
/// to 31.
fn date_in_name(name: &str) -> Option<String> {
    let date = name.strip_prefix(NAME_START)?.strip_suffix(NAME_END)?;
    let mut parts = date.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let in_range = |text: &str, width: usize, range: std::ops::RangeInclusive<u32>| {
        text.len() == width
            && text.bytes().all(|byte| byte.is_ascii_digit())
            && text.parse().is_ok_and(|number| range.contains(&number))
    };
    (in_range(year, 4, 0..=9999) && in_range(month, 2, 1..=12) && in_range(day, 2, 1..=31))
        .then(|| date.to_owned())
}

/// Deletes the file of `date`, as the text of what went wrong.
fn delete(directory: &Path, date: &str) -> Result<(), String> {
    let path = directory.join(day_file_name(date));
    fs::remove_file(&path).map_err(|error| format!("cannot delete {}: {error}", path.display()))
}
