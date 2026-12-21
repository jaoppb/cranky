//! Keeps the newest crash reports of the state directory and deletes the rest at startup.

use super::report::ReportName;
use std::path::Path;

/// How many reports stay in the state directory.
const KEPT: usize = 10;

/// Deletes all but the newest [`KEPT`] crash reports of `directory`, ordered by the timestamp in
/// their name, then the pid, then the counter. Only regular files named
/// `crash-<digits>-<digits>-<digits>.txt` count; anything else, a symlink included, is left alone.
/// A missing or unreadable directory is skipped and a failed delete is logged, never fatal.
pub(in crate::app) fn prune_crash_reports(directory: &Path) {
    let Ok(listing) = std::fs::read_dir(directory) else {
        return;
    };
    let mut reports: Vec<ReportName> = listing
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| ReportName::parse(entry.file_name().to_str()?))
        .collect();
    reports.sort_unstable();
    let stale = reports.len().saturating_sub(KEPT);
    for name in reports.into_iter().take(stale) {
        if let Err(error) = std::fs::remove_file(directory.join(name.to_string())) {
            log_prune_failed(&name, &error);
        }
    }
}

/// Logs at `warn` that the old report `name` could not be deleted. Out of line to keep its caller
/// under `cognitive_complexity`.
fn log_prune_failed(name: &ReportName, error: &std::io::Error) {
    tracing::warn!(report = %name, %error, "Could not delete an old crash report");
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::TestHome;

    fn touch(directory: &Path, name: &str) {
        std::fs::write(directory.join(name), "report").unwrap();
    }

    fn names(directory: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn test_the_newest_ten_stay_and_other_files_are_untouched() {
        let home = TestHome::new("prune");
        for seconds in 1..=12 {
            touch(home.path(), &format!("crash-{seconds}-1-1.txt"));
        }
        touch(home.path(), "crash-notes.txt");
        touch(home.path(), "crash-1-2.txt");
        std::fs::create_dir(home.path().join("crash-99-1-1.txt")).unwrap();

        prune_crash_reports(home.path());

        let mut expected: Vec<String> = (3..=12)
            .map(|seconds| format!("crash-{seconds}-1-1.txt"))
            .chain(["crash-notes.txt", "crash-1-2.txt", "crash-99-1-1.txt"].map(str::to_owned))
            .collect();
        expected.sort();
        assert_eq!(names(home.path()), expected);
    }

    #[test]
    fn test_ten_or_fewer_reports_are_all_kept() {
        let home = TestHome::new("prune-few");
        for seconds in 1..=10 {
            touch(home.path(), &format!("crash-{seconds}-1-1.txt"));
        }

        prune_crash_reports(home.path());

        assert_eq!(names(home.path()).len(), 10);
    }

    #[test]
    fn test_one_timestamp_is_ordered_by_pid_then_counter() {
        let home = TestHome::new("prune-ties");
        touch(home.path(), "crash-5-2-1.txt");
        touch(home.path(), "crash-5-1-9.txt");
        touch(home.path(), "crash-5-1-10.txt");
        for seconds in 6..=13 {
            touch(home.path(), &format!("crash-{seconds}-1-1.txt"));
        }

        prune_crash_reports(home.path());

        let kept = names(home.path());
        assert!(!kept.contains(&"crash-5-1-9.txt".to_owned()));
        assert!(kept.contains(&"crash-5-1-10.txt".to_owned()));
        assert!(kept.contains(&"crash-5-2-1.txt".to_owned()));
    }

    #[test]
    fn test_a_symlink_named_like_a_report_is_left_alone() {
        let home = TestHome::new("prune-link");
        touch(home.path(), "target");
        std::os::unix::fs::symlink("target", home.path().join("crash-1-1-1.txt")).unwrap();
        for seconds in 2..=11 {
            touch(home.path(), &format!("crash-{seconds}-1-1.txt"));
        }

        prune_crash_reports(home.path());

        assert!(home.path().join("crash-1-1-1.txt").is_symlink());
    }

    #[test]
    fn test_a_missing_directory_does_nothing() {
        let home = TestHome::new("prune-missing");

        prune_crash_reports(&home.path().join("absent"));

        assert!(home.is_empty());
    }
}
