//! The instance name of a bar started without `--instance`: `default`, whatever the session's
//! display is, so a second unnamed bar is refused while the first keeps running.

use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq};
use std::process::Stdio;
use tokio::process::Command;

pub(super) fn cases() -> Vec<Case> {
    vec![case!(instance::refuses_a_second_unnamed_bar)]
}

/// A second `cranky` with no `--instance` exits 1 with the refusal message, and the first bar,
/// which holds `default`, is still on screen and still answers.
async fn refuses_a_second_unnamed_bar() -> Outcome {
    let (_devices, config, mut app) = super::started().await?;
    let second = Command::new(env!("CARGO_BIN_EXE_cranky"))
        .env("XDG_CONFIG_HOME", config.home())
        .env("XDG_STATE_HOME", config.home().join("state"))
        .stdin(Stdio::null())
        .output()
        .await
        .context("run a second cranky")?;
    let message = String::from_utf8_lossy(&second.stderr).into_owned();
    ensure_eq(
        "the second bar's exit code",
        &second.status.code(),
        &Some(1),
    )?;
    ensure(
        || message.contains("already running") && message.contains("--instance"),
        || format!("the refusal does not say what to do:\n{message}"),
    )?;
    app.until_bar_shows(super::PROBE, super::probe_height()?)
        .await?;
    app.stop_cleanly().await
}
