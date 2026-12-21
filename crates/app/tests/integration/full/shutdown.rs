//! How the bar ends on a signal: cleanly, with its log on disk, when it answers; by SIGKILL, on
//! its deadline or on a second signal, when a script has frozen it.

use crate::app::RunningApp;
use crate::app::config::{ConfigDir, FROZEN_MARKER};
use crate::cases::{Case, case};
use crate::support::{Failure, Outcome, WAIT, ensure, ensure_eq, within};
use std::os::unix::process::ExitStatusExt;
use std::time::{Duration, Instant};

/// SIGKILL, what a forced end is.
const SIGKILL: i32 = 9;

/// The bar's deadline after the first signal, and a margin over the grace period for a second
/// signal to count.
const DEADLINE: Duration = Duration::from_secs(3);
const PAST_GRACE: Duration = Duration::from_millis(700);

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(shutdown::ends_on_sigterm),
        case!(shutdown::ends_on_sigint),
        case!(shutdown::ends_on_sighup),
        case!(shutdown::is_killed_at_its_deadline_when_frozen),
        case!(shutdown::is_killed_by_a_second_signal_when_frozen),
    ]
}

async fn ends_on_sigterm() -> Outcome {
    ends_cleanly_on("TERM", "SIGTERM").await
}

async fn ends_on_sigint() -> Outcome {
    ends_cleanly_on("INT", "SIGINT").await
}

async fn ends_on_sighup() -> Outcome {
    ends_cleanly_on("HUP", "SIGHUP").await
}

/// A bar that answers exits with status 0 on the signal `name`, and its log file on disk says
/// which signal it was and ends with the closing line.
async fn ends_cleanly_on(name: &str, full_name: &str) -> Outcome {
    let (_devices, _config, mut app) = super::started().await?;
    app.send(name).await?;
    let status = app.exit_within(WAIT).await?;
    let log = app.logged_on_disk();
    ensure(
        || status.success(),
        || format!("{full_name} ended the bar with {status}:\n{}", app.logged()),
    )?;
    ensure(
        || log.contains(&format!("Received {full_name}, stopping.")),
        || format!("the log file does not name {full_name}:\n{log}"),
    )?;
    ensure(
        || log.trim_end().ends_with("Cranky stopped."),
        || format!("the log file does not end with the closing line:\n{log}"),
    )
}

/// Starts the frozen bar and waits until it says it is stuck, so its handlers are installed.
pub(super) async fn frozen() -> Outcome<(ConfigDir, RunningApp)> {
    let config = ConfigDir::create_frozen()?;
    let app = RunningApp::start(&config)?;
    within("the probe to freeze", marker_logged(&app))
        .await
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    Ok((config, app))
}

async fn marker_logged(app: &RunningApp) {
    while !app.logged().contains(FROZEN_MARKER) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Fails unless `app` was ended by SIGKILL, which is the documented forced end.
fn ensure_killed(status: std::process::ExitStatus) -> Outcome {
    ensure_eq(
        "the signal that ended the bar",
        &status.signal(),
        &Some(SIGKILL),
    )
}

/// One SIGTERM to a frozen bar ends it by SIGKILL at its deadline, not before and not later.
async fn is_killed_at_its_deadline_when_frozen() -> Outcome {
    let (_config, mut app) = frozen().await?;
    let sent = Instant::now();
    app.send("TERM").await?;
    let status = app.exit_within(WAIT).await?;
    let elapsed = sent.elapsed();
    ensure_killed(status)?;
    ensure(
        || elapsed >= DEADLINE.saturating_sub(Duration::from_millis(200)),
        || format!("the frozen bar went after {elapsed:?}, before its deadline"),
    )
}

/// A second SIGTERM, past the grace period, ends a frozen bar at once.
async fn is_killed_by_a_second_signal_when_frozen() -> Outcome {
    let (_config, mut app) = frozen().await?;
    let sent = Instant::now();
    app.send("TERM").await?;
    tokio::time::sleep(PAST_GRACE).await;
    app.send("TERM").await?;
    let status = app.exit_within(WAIT).await?;
    let elapsed = sent.elapsed();
    ensure_killed(status)?;
    ensure(
        || elapsed < DEADLINE,
        || format!("the second signal did nothing: the bar went after {elapsed:?}"),
    )
}
