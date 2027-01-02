//! What a module saves with `sys.store` is there after the real bar stops and starts again, and
//! `cranky config check`, which runs the same script, writes nothing.

use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::support::{Context, Failure, Outcome, ensure, ensure_eq, within};
use std::process::Stdio;
use tokio::process::Command;

/// A bar whose `init` counts its runs in `sys.store` and logs the count.
const LUA: &str = r#"function init()
	local runs = (sys.store.get("runs") or 0) + 1
	sys.store.set("runs", runs)
	sys.log.info("the probe has run " .. runs .. " times")
end
function metadata() return { subscriptions = {}, styles = { "probe" } } end
function refresh() end
function render(monitor)
	return ui.flex({ class = "root", children = {} })
end
"#;

/// [`LUA`] in Rhai.
const RHAI: &str = r#"fn init() {
	let runs = sys.store.get("runs");
	if runs == () { runs = 0; }
	runs += 1;
	sys.store.set("runs", runs);
	sys.log.info("the probe has run " + runs + " times");
}
fn metadata() { #{ subscriptions: [], styles: ["probe"] } }
fn refresh() {}
fn render(monitor) { ui.flex(#{ class: "root", children: [] }) }
"#;

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(store::keeps_what_a_lua_module_saved_over_a_restart),
        case!(store::keeps_what_a_rhai_module_saved_over_a_restart),
        case!(store::clears_what_a_module_saved_with_and_without_a_bar),
    ]
}

async fn keeps_what_a_lua_module_saved_over_a_restart() -> Outcome {
    keeps_over_a_restart("lua", LUA).await
}

async fn keeps_what_a_rhai_module_saved_over_a_restart() -> Outcome {
    keeps_over_a_restart("rhai", RHAI).await
}

/// `store clear` empties a running bar's data and reloads the module, and deletes the file itself
/// once the bar is gone.
async fn clears_what_a_module_saved_with_and_without_a_bar() -> Outcome {
    let config = ConfigDir::create(super::PROBE, super::PROBE_HEIGHT)?;
    config.replace_probe("lua", LUA)?;
    let app = RunningApp::start(&config)?;
    within(
        "the probe to run",
        logged(&app, "the probe has run 1 times"),
    )
    .await?;
    store_prints(&config, &["clear", "probe"], "probe\n").await?;
    // The reloaded module counts from nothing again.
    within("the probe to be reloaded", logged_twice(&app)).await?;
    app.stop_cleanly().await?;
    store_prints(&config, &["clear", "--all"], "probe\n").await?;
    store_prints(&config, &["list"], "").await
}

/// Runs `cranky store <args>` on the state of the app on `config` and fails unless it prints
/// `printed`.
async fn store_prints(config: &ConfigDir, args: &[&str], printed: &str) -> Outcome {
    let ran = Command::new(env!("CARGO_BIN_EXE_cranky"))
        .arg("store")
        .args(args)
        .env("XDG_STATE_HOME", config.home().join("state"))
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = within("cranky store to end", ran)
        .await?
        .context("run cranky store")?;
    ensure_eq("the exit code", &output.status.code(), &Some(0))?;
    ensure_eq(
        "what it printed",
        &String::from_utf8_lossy(&output.stdout).as_ref(),
        &printed,
    )
}

async fn logged_twice(app: &RunningApp) {
    while app.logged().matches("the probe has run 1 times").count() < 2 {
        tokio::time::sleep(super::LOOK).await;
    }
}

/// Checks the configuration, which must create no state, then runs the bar twice, stopping it
/// with SIGTERM right after each `init`, before the store would have written by itself.
async fn keeps_over_a_restart(extension: &str, script: &str) -> Outcome {
    let config = ConfigDir::create(super::PROBE, super::PROBE_HEIGHT)?;
    config.replace_probe(extension, script)?;
    check_writes_nothing(&config).await?;
    run_until_logged(&config, "the probe has run 1 times").await?;
    run_until_logged(&config, "the probe has run 2 times").await
}

/// `cranky config check` passes, having run the script, and leaves no state directory.
async fn check_writes_nothing(config: &ConfigDir) -> Outcome {
    let state = config.home().join("state");
    let checked = Command::new(env!("CARGO_BIN_EXE_cranky"))
        .args(["config", "check"])
        .env("XDG_CONFIG_HOME", config.home())
        .env("XDG_STATE_HOME", &state)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = within("cranky config check to end", checked)
        .await?
        .context("run cranky config check")?;
    ensure_eq("the exit code", &output.status.code(), &Some(0))?;
    ensure(
        || !state.exists(),
        || "config check created the state directory".to_string(),
    )
}

async fn run_until_logged(config: &ConfigDir, line: &str) -> Outcome {
    let app = RunningApp::start(config)?;
    within("the probe to log its runs", logged(&app, line))
        .await
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    app.stop_cleanly().await
}

async fn logged(app: &RunningApp, line: &str) {
    while !app.logged().contains(line) {
        tokio::time::sleep(super::LOOK).await;
    }
}
