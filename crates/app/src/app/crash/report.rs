//! The text of a crash report and the file it is written to.

use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

/// The three numbers of a report's file name, `crash-<seconds>-<pid>-<counter>.txt`: the Unix
/// time of the panic, the process and which panic of the process it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ReportName {
    seconds: u64,
    pid: u32,
    counter: u32,
}

impl ReportName {
    /// The name of the report the `counter`th panic of process `pid` wrote at `seconds`.
    #[must_use]
    pub(super) const fn new(seconds: u64, pid: u32, counter: u32) -> Self {
        Self {
            seconds,
            pid,
            counter,
        }
    }

    /// The name a file called `file_name` has, `None` unless the whole name is
    /// `crash-<digits>-<digits>-<digits>.txt`.
    #[must_use]
    pub(super) fn parse(file_name: &str) -> Option<Self> {
        let stem = file_name.strip_prefix("crash-")?.strip_suffix(".txt")?;
        let mut parts = stem.split('-');
        let seconds = number(parts.next()?)?;
        let pid = number(parts.next()?)?;
        let counter = number(parts.next()?)?;
        parts
            .next()
            .is_none()
            .then(|| Self::new(seconds, pid, counter))
    }
}

/// `text` as a number when it is only ASCII digits.
fn number<T: std::str::FromStr>(text: &str) -> Option<T> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())?
}

impl std::fmt::Display for ReportName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "crash-{}-{}-{}.txt",
            self.seconds, self.pid, self.counter
        )
    }
}

/// What a crash report says: the version, the module, where the panic was and what it said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CrashReport {
    module: String,
    location: String,
    message: String,
}

impl CrashReport {
    /// A report of a panic in `module` at `location` that said `message`.
    #[must_use]
    pub(super) const fn new(module: String, location: String, message: String) -> Self {
        Self {
            module,
            location,
            message,
        }
    }

    /// The four lines of the file, the message last because it can span lines.
    fn text(&self) -> String {
        format!(
            "cranky: {}\nmodule: {}\nlocation: {}\nmessage: {}\n",
            env!("CARGO_PKG_VERSION"),
            self.module,
            self.location,
            self.message
        )
    }
}

/// Writes `report` into `directory` as the new private file (mode 0600) `name` and returns its path.
///
/// # Errors
///
/// Returns the I/O error when the directory is missing or unwritable, or a file of that name
/// exists: an existing report is never overwritten.
pub(super) fn write_crash_report(
    directory: &Path,
    name: ReportName,
    report: &CrashReport,
) -> io::Result<PathBuf> {
    let path = directory.join(name.to_string());
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(report.text().as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::TestHome;
    use std::os::unix::fs::PermissionsExt as _;

    fn report() -> CrashReport {
        CrashReport::new(
            "main[2]/clock".to_owned(),
            "src/lib.rs:3:5".to_owned(),
            "boom\nsecond line".to_owned(),
        )
    }

    fn name(counter: u32) -> ReportName {
        ReportName::new(1_700_000_000, 42, counter)
    }

    #[test]
    fn test_the_file_holds_the_four_lines_in_order() {
        let home = TestHome::new("crash-report");

        let path = write_crash_report(home.path(), name(1), &report()).unwrap();

        assert_eq!(path, home.path().join("crash-1700000000-42-1.txt"));
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            format!(
                "cranky: {}\nmodule: main[2]/clock\nlocation: src/lib.rs:3:5\nmessage: boom\nsecond line\n",
                env!("CARGO_PKG_VERSION")
            )
        );
    }

    #[test]
    fn test_the_file_is_private_to_the_user() {
        let home = TestHome::new("crash-report");

        let path = write_crash_report(home.path(), name(1), &report()).unwrap();

        let mode = std::fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn test_a_missing_directory_is_an_error_and_is_not_created() {
        let home = TestHome::new("crash-report");
        let missing = home.path().join("absent");

        let error = write_crash_report(&missing, name(1), &report()).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!missing.exists());
    }

    #[test]
    fn test_two_reports_of_one_second_get_two_files() {
        let home = TestHome::new("crash-report");

        let first = write_crash_report(home.path(), name(1), &report()).unwrap();
        let second = write_crash_report(home.path(), name(2), &report()).unwrap();

        assert_ne!(first, second);
        assert!(first.exists() && second.exists());
    }

    #[test]
    fn test_a_name_taken_is_refused_and_its_file_kept() {
        let home = TestHome::new("crash-report");
        let path = write_crash_report(home.path(), name(1), &report()).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        let other = CrashReport::new(
            "unknown".to_owned(),
            "unknown".to_owned(),
            "other".to_owned(),
        );

        let error = write_crash_report(home.path(), name(1), &other).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(path).unwrap(), before);
    }

    #[test]
    fn test_only_a_whole_report_name_parses() {
        assert_eq!(
            ReportName::parse("crash-12-34-5.txt"),
            Some(ReportName::new(12, 34, 5))
        );
        for name in [
            "crash-notes.txt",
            "crash-1-2.txt",
            "crash-1-2-3-4.txt",
            "crash-1-2-3.txt.bak",
            "xcrash-1-2-3.txt",
            "crash-1-+2-3.txt",
            "crash--2-3.txt",
        ] {
            assert_eq!(ReportName::parse(name), None, "{name}");
        }
    }
}
