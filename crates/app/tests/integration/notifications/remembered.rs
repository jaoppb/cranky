//! Do not disturb over a restart of the real bar.

use super::command_line::{prints, serving};
use super::notify_bar::{ENABLED, QUIET_PROBE, bar_on};
use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure_eq};
use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(remembered::do_not_disturb_is_on_after_a_restart),
        case!(remembered::a_read_only_state_home_keeps_it_for_the_run_only),
        case!(remembered::clearing_its_saved_data_turns_do_not_disturb_off_at_once),
    ]
}

/// Turns do not disturb on in `app`, then stops it with SIGTERM.
async fn turned_on_and_stopped(app: RunningApp) -> Outcome {
    serving(&app).await?;
    prints(&app, &["dnd", "on"], "on\n").await?;
    app.stop_cleanly().await
}

/// Starts the bar again on `config` and fails unless `dnd status` prints `printed`.
async fn restarted_prints(config: &ConfigDir, printed: &str) -> Outcome {
    let app = RunningApp::start(config)?;
    serving(&app).await?;
    prints(&app, &["dnd", "status"], printed).await?;
    app.stop_cleanly().await
}

async fn do_not_disturb_is_on_after_a_restart() -> Outcome {
    let (config, app) = bar_on(ENABLED, QUIET_PROBE).await?;
    turned_on_and_stopped(app).await?;
    restarted_prints(&config, "on\n").await
}

async fn a_read_only_state_home_keeps_it_for_the_run_only() -> Outcome {
    let toml = format!("[surface.main]\nmodule = \"probe\"\nheight = 40\n{ENABLED}");
    let config = ConfigDir::create_probed([0, 0, 255], &toml, QUIET_PROBE)?;
    read_only_state_home(&config)?;
    turned_on_and_stopped(RunningApp::start(&config)?).await?;
    restarted_prints(&config, "off\n").await
}

async fn clearing_its_saved_data_turns_do_not_disturb_off_at_once() -> Outcome {
    let (config, app) = bar_on(ENABLED, QUIET_PROBE).await?;
    serving(&app).await?;
    prints(&app, &["dnd", "on"], "on\n").await?;
    let cleared = app
        .output(&["store", "clear", "cranky.notifications"])
        .await?;
    ensure_eq(
        "what store clear prints",
        &String::from_utf8_lossy(&cleared.stdout).as_ref(),
        &"cranky.notifications\n",
    )?;
    prints(&app, &["dnd", "status"], "off\n").await?;
    app.stop_cleanly().await?;
    restarted_prints(&config, "off\n").await
}

/// Makes the state home of `config`, the folder above `cranky/`, before the bar first starts, and
/// takes the right to write in it away.
fn read_only_state_home(config: &ConfigDir) -> Outcome {
    let home = config.home().join("state");
    std::fs::create_dir(&home).context("create the state home")?;
    std::fs::set_permissions(&home, Permissions::from_mode(0o500)).context("make it read-only")
}
