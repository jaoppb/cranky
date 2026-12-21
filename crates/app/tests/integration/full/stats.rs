//! `cranky module stats` against a running bar: the module that spends the most time is listed
//! first, and the script is where it spends it.

use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq};
use crate::wayland::sway;
use serde_json::Value;

/// What a render of the `slow` module spends, in microseconds, at the least.
const SLOW_RENDER_US: u64 = 50_000;

pub(super) fn cases() -> Vec<Case> {
    vec![case!(stats::lists_the_slow_module_first)]
}

/// With a root that embeds a module that spends 50 ms in `render`, `module stats --json` lists
/// that module first, with the script as its largest stage, and the text form starts with it.
async fn lists_the_slow_module_first() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let config = ConfigDir::create_with_slow_child(super::PROBE, super::PROBE_HEIGHT)?;
    let mut app = RunningApp::start(&config)?;
    app.until_bar_shows(super::PROBE, super::probe_height()?)
        .await?;

    let json = app.output(&["module", "stats", "--json"]).await?;
    ensure(
        || json.status.success(),
        || format!("module stats --json ended with {}", json.status),
    )?;
    let reply: Value = serde_json::from_slice(&json.stdout).context("parse the stats")?;
    check_first_module(&reply)?;

    let text = app.output(&["module", "stats"]).await?;
    let table = String::from_utf8_lossy(&text.stdout).into_owned();
    let first = table.lines().nth(1).unwrap_or_default();
    ensure(
        || first.starts_with("main/slow"),
        || format!("the first line of data is not main/slow:\n{table}"),
    )?;
    app.stop_cleanly().await
}

/// Fails unless the first module of `reply` is `main/slow` and running, and its largest stage on
/// its output is the script, with at least one render's worth of time.
fn check_first_module(reply: &Value) -> Outcome {
    let text = |path: &str| reply.pointer(path).and_then(Value::as_str);
    ensure_eq(
        "the first module",
        &text("/stats/modules/0/module"),
        &Some("main/slow"),
    )?;
    ensure_eq(
        "its state",
        &text("/stats/modules/0/state"),
        &Some("running"),
    )?;
    let stages = stages_of_its_output(reply)?;
    let total = |stage: &Value| stage.get("total_us").and_then(Value::as_u64).unwrap_or(0);
    let largest = stages
        .iter()
        .max_by_key(|(_, stage)| total(stage))
        .map(|(name, _)| name.as_str());
    ensure_eq("the largest stage", &largest, &Some("script"))?;
    let script = stages.get("script").map_or(0, total);
    ensure(
        || script >= SLOW_RENDER_US,
        || format!("the script total is {script} us, under {SLOW_RENDER_US}"),
    )
}

/// The stages of the first module of `reply` on its only output.
fn stages_of_its_output(reply: &Value) -> Outcome<&serde_json::Map<String, Value>> {
    let monitors = reply
        .pointer("/stats/modules/0/monitors")
        .and_then(Value::as_object)
        .context("the monitors")?;
    let row = monitors.values().next().context("a row for the output")?;
    row.get("stages")
        .and_then(Value::as_object)
        .context("the stages")
}
