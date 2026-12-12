use cranky_env::domain::AppEnvironment;
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Sends the tracing output to stdout and to `cranky.log` under the cache directory; the guard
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

/// The non-blocking writer of the daily `cranky.log`, or `None` after a warning on stderr when
/// the file cannot be created.
fn open_log_file(env: &AppEnvironment) -> Option<(NonBlocking, WorkerGuard)> {
    let directory = env.xdg_cache_home().as_path().join("cranky");
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("cranky.log")
        .build(&directory);
    match appender {
        Ok(appender) => Some(tracing_appender::non_blocking(appender)),
        Err(error) => {
            warn_log_unavailable(&directory, &error);
            None
        }
    }
}

/// Tells on stderr that `directory` cannot hold `cranky.log`, so the bar logs to stdout alone.
fn warn_log_unavailable(directory: &std::path::Path, error: &tracing_appender::rolling::InitError) {
    use std::io::Write;
    let _ = writeln!(
        std::io::stderr(),
        "Warning: cannot write the log file in {}: {error}; logging to stdout only",
        directory.display()
    );
}
