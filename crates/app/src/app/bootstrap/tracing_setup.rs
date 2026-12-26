use super::log_queue::counted;
use cranky_env::domain::{AppEnvironment, LogQueue};
use cranky_fs::{PrivateDirError, ensure_private};
use std::path::PathBuf;
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Sends the tracing output to stdout and to `cranky.log` in the state directory of the instance; the guard
/// flushes the file when dropped.
///
/// When the log file cannot be created, the output goes to stdout alone, a warning on stderr
/// says why and there is no guard: a bar that could run is not refused for want of a log.
pub(super) fn init_tracing(env: &AppEnvironment) -> Option<WorkerGuard> {
    let file = open_log_file(env);

    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(env.rust_log().as_str()));

    let (writer, guard) = match file {
        Some((writer, guard)) => (Some(writer), Some(guard)),
        None => (None, None),
    };
    tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stdout))
        .with(writer.map(|writer| {
            tracing_subscriber::fmt::layer()
                .with_writer(writer)
                .with_ansi(false)
        }))
        .init();

    guard
}

/// Creates the state directory of the instance, `cranky` under the state home first, each one
/// private to the user, and returns it.
///
/// The directory holds what the instance writes: the logs now, the stats and the crash reports
/// later. It is safe to call again.
///
/// # Errors
///
/// Returns a [`PrivateDirError`] when either directory cannot be created, is a symlink or a file,
/// or belongs to someone else.
pub(in crate::app) fn prepare_state_dir(env: &AppEnvironment) -> Result<PathBuf, PrivateDirError> {
    ensure_private(&env.state_root())?;
    let directory = env.state_dir();
    ensure_private(&directory)?;
    Ok(directory)
}

/// The non-blocking writer of the daily `cranky.log`, keeping the newest 30 files, or `None`
/// after a warning on stderr when the state directory or the file cannot be created.
fn open_log_file(env: &AppEnvironment) -> Option<(NonBlocking, WorkerGuard)> {
    let directory = match prepare_state_dir(env) {
        Ok(directory) => directory,
        Err(error) => {
            warn_log_unavailable(&error);
            return None;
        }
    };
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("cranky.log")
        .max_log_files(MAX_LOG_FILES)
        .build(&directory);
    match appender {
        Ok(appender) => {
            warn_log_queue_rejected(env.log_queue());
            Some(counted(appender, env.log_queue().lines()))
        }
        Err(error) => {
            warn_log_unavailable(&error);
            None
        }
    }
}

/// How many `cranky.log.<date>` files stay in the state directory, the one being written
/// included.
const MAX_LOG_FILES: usize = 30;

/// Tells on stderr that the log file cannot be written, so the bar logs to stdout alone.
fn warn_log_unavailable(error: &dyn std::fmt::Display) {
    use std::io::Write;
    let _ = writeln!(
        std::io::stderr(),
        "Warning: cannot write the log file: {error}; logging to stdout only"
    );
}

/// Tells on stderr that the value of `CRANKY_LOG_QUEUE` was not taken, if it was not.
fn warn_log_queue_rejected(queue: &LogQueue) {
    use std::io::Write;
    if let Some(value) = queue.rejected() {
        let _ = writeln!(
            std::io::stderr(),
            "Warning: CRANKY_LOG_QUEUE={value:?} is not a number from 1 to 128000; using {} lines",
            queue.lines()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_env::domain::InstanceName;
    use cranky_test_utils::TestHome;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    fn names_in(directory: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn test_the_state_dir_is_created_private_under_a_private_cranky_dir() {
        let home = TestHome::new("state-dir");
        let env = home.fresh_env();

        let directory = prepare_state_dir(&env).unwrap();

        assert_eq!(directory, home.path().join("state/cranky/default"));
        for path in [env.state_root(), directory] {
            let mode = fs::metadata(path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
    }

    #[test]
    fn test_two_instances_get_two_state_dirs() {
        let home = TestHome::new("state-dir-two");
        let dev = home
            .fresh_env()
            .with_instance(InstanceName::parse("dev").unwrap());

        let first = prepare_state_dir(&home.fresh_env()).unwrap();
        let second = prepare_state_dir(&dev).unwrap();

        assert_ne!(first, second);
        assert!(first.is_dir() && second.is_dir());
    }

    #[test]
    fn test_a_symlinked_or_file_state_dir_is_refused() {
        let home = TestHome::new("state-dir-unsafe");
        let env = home.fresh_env();
        let target = home.path().join("elsewhere");
        fs::create_dir_all(&target).unwrap();
        fs::create_dir_all(env.state_root()).unwrap();
        std::os::unix::fs::symlink(&target, env.state_dir()).unwrap();

        assert!(prepare_state_dir(&env).is_err());
        assert!(open_log_file(&env).is_none());
        assert_eq!(names_in(&target), Vec::<String>::new());

        let other = home
            .fresh_env()
            .with_instance(InstanceName::parse("file").unwrap());
        fs::write(other.state_dir(), "").unwrap();
        assert!(open_log_file(&other).is_none());
    }

    #[test]
    fn test_only_the_newest_thirty_log_files_stay() {
        let home = TestHome::new("log-retention");
        let env = home.fresh_env();
        let directory = prepare_state_dir(&env).unwrap();
        for day in 1..=35 {
            // The appender prunes by creation time, which a filesystem keeps only to a few ms.
            std::thread::sleep(std::time::Duration::from_millis(10));
            fs::write(directory.join(format!("cranky.log.2001-01-{day:02}")), "").unwrap();
        }
        fs::write(directory.join("stats.json"), "").unwrap();

        let opened = open_log_file(&env);

        assert!(opened.is_some());
        let names = names_in(&directory);
        let logs = names
            .iter()
            .filter(|name| name.starts_with("cranky.log."))
            .count();
        assert_eq!(logs, 30, "{names:?}");
        assert!(!names.contains(&"cranky.log.2001-01-01".to_owned()));
        assert!(names.contains(&"cranky.log.2001-01-35".to_owned()));
        assert!(names.contains(&"stats.json".to_owned()));
    }
}
