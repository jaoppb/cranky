//! The real binary: the service starts and stops as `[notifications] enabled` says, on a thread
//! of its own, whatever the modules subscribe to.

use super::client::{Client, NAME, Note};
use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome, WAIT, ensure, ensure_eq, within, within_for};
use std::path::{Path, PathBuf};
use std::time::Duration;
use zbus::fdo::RequestNameFlags;

const BLUE: [u8; 3] = [0, 0, 255];

const HEIGHT: u32 = 40;

/// The height of the bar, as a screenshot counts it.
const ROWS: usize = 40;

/// The comm of the service's thread: the kernel keeps 15 bytes of `cranky-notifications`.
const THREAD: &str = "cranky-notifica";

/// A probe that marks, in `{dir}`, what it reads of the notifications: the summary of each
/// entry, and that do not disturb is on with an empty list. An entry `dnd` turns do not disturb
/// on, and an entry `freeze` keeps the thread of the bar busy until the case marks `release`, or
/// for thirty seconds of real time, so that a bar nobody stops does not spin for ever.
const PROBE: &str = r#"local frozen = false
function init() end
function metadata() return { subscriptions = { "notifications" }, styles = { "probe" } } end
function refresh()
	for _, item in ipairs(signals.notifications.items) do
		-- A request is sent after `refresh`, not after `render`.
		if item.summary == "dnd" then sys.notifications.set_dnd(true) end
	end
end
local function mark(name) sys.exec("touch '{dir}/" .. name .. "'") end
function render(monitor)
	local state = signals.notifications
	for _, item in ipairs(state.items) do
		mark("saw-" .. item.summary)
		if state.dnd then mark("dnd-on") end
		if item.summary == "freeze" and not frozen then
			frozen = true
			mark("looping")
			local limit = os.time() + 30
			local released
			repeat released = io.open('{dir}/release') until released or os.time() >= limit
			if released then released:close() end
		end
	end
	if state.available and state.dnd and #state.items == 0 then mark("quiet") end
	return ui.flex({ class = "root", children = {} })
end
"#;

/// A probe that subscribes and keeps what it reads to itself.
pub(crate) const QUIET_PROBE: &str = r#"function init() end
function metadata() return { subscriptions = { "notifications" }, styles = { "probe" } } end
function refresh() end
function render(monitor)
	local count = #signals.notifications.items
	return ui.flex({ class = "root", children = {} })
end
"#;

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(notify_bar::enabled_owns_the_name_and_a_notification_reaches_a_module),
        case!(notify_bar::a_subscriber_never_claims_the_name_without_the_switch),
        case!(notify_bar::a_reload_releases_and_claims_the_name_keeping_do_not_disturb),
        case!(notify_bar::a_module_stuck_in_a_loop_does_not_delay_notify),
        case!(notify_bar::no_log_line_holds_notification_text),
        case!(notify_bar::the_log_names_the_daemon_that_has_the_name),
    ]
}

fn toml(table: &str) -> String {
    format!("[surface.main]\nmodule = \"probe\"\nheight = {HEIGHT}\n{table}")
}

pub(crate) const ENABLED: &str = "[notifications]\nenabled = true\n";

/// The directory the probe marks in.
fn marks() -> Outcome<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR")?;
    let marks = Path::new(&runtime).join(format!("marks-{}", std::process::id()));
    std::fs::create_dir_all(&marks).context("create the marks directory")?;
    Ok(marks)
}

/// A bar on the configuration `table`, its probe `script`, once its first frame is on screen.
pub(crate) async fn bar_on(table: &str, script: &str) -> Outcome<(ConfigDir, RunningApp)> {
    let script = script.replace("{dir}", &marks()?.to_string_lossy());
    let config = ConfigDir::create_probed(BLUE, &toml(table), &script)?;
    let mut app = RunningApp::start_with(&config, &[("RUST_LOG", "trace")])?;
    app.until_bar_shows(BLUE, ROWS).await?;
    Ok((config, app))
}

/// Waits for the probe to mark `name`.
async fn marked(name: &str) -> Outcome {
    let path = marks()?.join(name);
    within_for(WAIT.saturating_mul(2), name, appears(&path)).await
}

async fn appears(path: &Path) {
    while !path.exists() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Whether the bar has a thread of the service.
fn has_thread(app: &RunningApp) -> Outcome<bool> {
    let pid = app.pid().context("the app has exited")?;
    let tasks = std::fs::read_dir(format!("/proc/{pid}/task")).context("list the threads")?;
    let named = |task: std::fs::DirEntry| std::fs::read_to_string(task.path().join("comm")).ok();
    Ok(tasks
        .flatten()
        .filter_map(named)
        .any(|comm| comm.trim_end() == THREAD))
}

async fn enabled_owns_the_name_and_a_notification_reaches_a_module() -> Outcome {
    let client = Client::connect().await?;
    let (_config, app) = bar_on(ENABLED, PROBE).await?;
    client.until_owned().await?;
    client.notify(Note::new("hello")).await?;
    marked("saw-hello").await?;
    ensure(
        || has_thread(&app).is_ok_and(|has| has),
        || "no thread".to_owned(),
    )?;
    app.stop_cleanly().await?;
    ensure_eq("the owner after SIGTERM", &client.owner().await?, &None)
}

async fn a_subscriber_never_claims_the_name_without_the_switch() -> Outcome {
    let client = Client::connect().await?;
    let (_config, app) = bar_on("", PROBE).await?;
    ensure_eq("the owner", &client.owner().await?, &None)?;
    ensure_eq("a thread", &has_thread(&app)?, &false)?;
    app.stop_cleanly().await
}

/// Turns notifications off by a reload, and fails unless `open` closes and the service goes.
async fn turn_off(
    config: &ConfigDir,
    app: &RunningApp,
    client: &mut Client,
) -> Outcome<(u32, u32)> {
    config.rewrite(&toml("[notifications]\nenabled = false\n"))?;
    let closed = client.closed().await?;
    client.until_free().await?;
    within("the thread to end", thread_ends(app)).await??;
    Ok(closed)
}

async fn thread_ends(app: &RunningApp) -> Outcome {
    while has_thread(app)? {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    Ok(())
}

async fn a_reload_releases_and_claims_the_name_keeping_do_not_disturb() -> Outcome {
    let mut client = Client::connect().await?;
    let (config, app) = bar_on(ENABLED, PROBE).await?;
    client.until_owned().await?;
    off_and_on(&config, &app, &mut client).await?;
    // Marked only once the service is back: the list was not empty before it stopped.
    marked("quiet").await?;
    app.stop_cleanly().await
}

/// Turns do not disturb on through the probe, then notifications off and on again.
async fn off_and_on(config: &ConfigDir, app: &RunningApp, client: &mut Client) -> Outcome {
    let id = client.notify(Note::new("dnd")).await?;
    marked("dnd-on").await?;
    ensure_eq("the close", &turn_off(config, app, client).await?, &(id, 1))?;
    config.rewrite(&toml(ENABLED))?;
    client.until_owned().await
}

async fn a_module_stuck_in_a_loop_does_not_delay_notify() -> Outcome {
    let client = Client::connect().await?;
    let (_config, app) = bar_on(ENABLED, PROBE).await?;
    client.until_owned().await?;
    freeze(&client).await?;
    // The loop ends only on `release`, so this is answered while the module is stuck.
    client.notify(Note::new("during")).await?;
    release()?;
    marked("saw-during").await?;
    app.stop_cleanly().await
}

/// Has the probe loop, and waits for it to be in the loop.
async fn freeze(client: &Client) -> Outcome {
    client.notify(Note::new("freeze")).await?;
    marked("looping").await
}

/// Lets the probe out of its loop.
fn release() -> Outcome {
    std::fs::write(marks()?.join("release"), "").context("release the probe")
}

/// Text that only a notification of the case holds.
const SECRETS: [&str; 3] = ["zebrasummary", "quokkabody", "okapisummary"];

/// Sends a notification, replaces it, closes it and leaves another for the stop.
async fn send_secrets(client: &Client) -> Outcome {
    let [summary, body, last] = SECRETS;
    let id = client.notify(Note::new(summary).saying(body)).await?;
    let replacement = Note::new(summary).saying(body).replacing(id);
    client.notify(replacement).await?;
    client.close(id).await.context("close")?;
    client.notify(Note::new(last).saying(body)).await?;
    Ok(())
}

async fn no_log_line_holds_notification_text() -> Outcome {
    let client = Client::connect().await?;
    let (_config, mut app) = bar_on(ENABLED, QUIET_PROBE).await?;
    client.until_owned().await?;
    send_secrets(&client).await?;
    let status = app.stop().await?;
    ensure(|| status.success(), || format!("the stop: {status}"))?;
    let logged = app.logged() + &app.logged_on_disk();
    ensure(
        || logged.contains("Notification 1 arrived"),
        || format!("the service logged nothing:\n{logged}"),
    )?;
    let leaked = |line: &&str| SECRETS.iter().any(|secret| line.contains(secret));
    let leaks: Vec<&str> = logged.lines().filter(leaked).take(3).collect();
    ensure(
        || leaks.is_empty(),
        || format!("text in the log: {leaks:#?}"),
    )
}

/// Waits until the bar has logged `text`.
async fn logs(app: &RunningApp, text: &str) {
    while !app.logged().contains(text) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn the_log_names_the_daemon_that_has_the_name() -> Outcome {
    let other = Client::connect().await?;
    other
        .connection()
        .request_name_with_flags(NAME, RequestNameFlags::empty())
        .await
        .context("own the name first")?;
    let unique = other.connection().unique_name().context("a unique name")?;
    let named = format!("{unique} (pid {}, ", std::process::id());
    let (_config, app) = bar_on(ENABLED, QUIET_PROBE).await?;
    within("the log to name the owner", logs(&app, &named)).await?;
    app.stop_cleanly().await
}
