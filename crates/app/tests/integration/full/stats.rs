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
    vec![
        case!(stats::lists_the_slow_module_first),
        case!(stats::sigterm_writes_the_partial_interval),
    ]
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

/// With `[stats] record = true` and an interval of 10 seconds, a SIGTERM shortly after start,
/// before any tick, still writes the partial interval: the day's file has a line for `main/slow`
/// whose `script` total covers the renders after the baseline, and the log ends with the closing
/// line, so the recorder finished before the shutdown point.
async fn sigterm_writes_the_partial_interval() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let config = ConfigDir::create_recording_slow_child(super::PROBE, super::PROBE_HEIGHT)?;
    let mut app = RunningApp::start(&config)?;
    app.until_bar_shows(super::PROBE, super::probe_height()?)
        .await?;
    // Hiding and showing the bar renders its modules again, after the recorder's baseline.
    super::hidden_by(&mut app, &["bar", "hide"]).await?;
    super::shown_by(&mut app, &["bar", "show"]).await?;

    app.send("TERM").await?;
    let status = app.exit_within(crate::support::WAIT).await?;
    ensure(
        || status.success(),
        || format!("SIGTERM ended the bar with {status}:\n{}", app.logged()),
    )?;
    check_flushed(&app.stats_on_disk(), &app.logged_on_disk())
}

/// Fails unless `lines` hold the renders of `main/slow` after the baseline and `log` ends with the
/// closing line.
fn check_flushed(lines: &[String], log: &str) -> Outcome {
    ensure_eq(
        "the flush wrote a recorded interval",
        &lines.is_empty(),
        &false,
    )?;
    let script = slow_script_total(lines)?;
    ensure(
        || script >= SLOW_RENDER_US,
        || format!("the script total is {script} us, under {SLOW_RENDER_US}:\n{lines:#?}"),
    )?;
    ensure(
        || log.trim_end().ends_with("Cranky stopped."),
        || format!("the log file does not end with the closing line:\n{log}"),
    )
}

/// The `script` microseconds of every line of `main/slow` in `lines`, added.
fn slow_script_total(lines: &[String]) -> Outcome<u64> {
    let mut total = 0_u64;
    for line in lines {
        let parsed: Value = serde_json::from_str(line).context("parse a stats line")?;
        if parsed.get("module").and_then(Value::as_str) != Some("main/slow") {
            continue;
        }
        let monitors = parsed.get("monitors").and_then(Value::as_object);
        for row in monitors.into_iter().flat_map(|rows| rows.values()) {
            let micros = row
                .pointer("/stages/script/total_us")
                .and_then(Value::as_u64);
            total = total.saturating_add(micros.unwrap_or(0));
        }
    }
    Ok(total)
}
