//! The full app and the input and clients around it: the real `cranky` on the sandbox's sway,
//! with the script module of a configuration a case wrote, clicked, and made to lose focus.
//!
//! Hyprland is not in the sandbox, so what needs it (the workspace widget, `focused` rules) stays
//! unit-tested with fakes.

use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::client::state::State;
use crate::client::{APP_ID, SecondClient, focus};
use crate::input::{Devices, KEY_ESCAPE};
use crate::support::{Outcome, ensure, ensure_eq, within};
use crate::wayland::sway::{self, Rgb};
use std::path::Path;
use std::time::Duration;

/// The colour of the probe module, and the height of its bar.
const PROBE: Rgb = [255, 0, 255];
const PROBE_HEIGHT: u32 = 40;

/// The size of the sandbox's only output.
const OUTPUT_WIDTH: u32 = 1280;
const OUTPUT_HEIGHT: u32 = 720;

/// How long a wait for a file sleeps between two looks.
const LOOK: Duration = Duration::from_millis(20);

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(full::shows_a_script_module),
        case!(full::runs_the_click_action_of_a_module),
        case!(full::hides_and_shows_a_bar_by_command),
        case!(full::ends_on_sigterm),
        case!(full::focuses_a_second_client),
        case!(full::delivers_a_key_to_the_focused_client),
    ]
}

/// Starts the app on a probe configuration and waits for its first frame.
async fn started() -> Outcome<(Devices, ConfigDir, RunningApp)> {
    // The sway is shared, and an earlier case may have left it at another scale.
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    // The seat needs its devices before the app binds it.
    let devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let config = ConfigDir::create(PROBE, PROBE_HEIGHT)?;
    let mut app = RunningApp::start(&config)?;
    let height =
        usize::try_from(PROBE_HEIGHT).map_err(|_| crate::support::Failure::new("height"))?;
    app.until_bar_shows(PROBE, height).await?;
    Ok((devices, config, app))
}

/// `started` returns only once a screenshot shows the module's colour, so reaching its end is
/// the proof; the app is killed when it drops.
async fn shows_a_script_module() -> Outcome {
    started().await.map(|_| ())
}

async fn runs_the_click_action_of_a_module() -> Outcome {
    let (mut devices, config, app) = started().await?;
    let marker = config.marker();
    ensure(
        || !marker.exists(),
        || "the marker exists before the click".to_string(),
    )?;
    devices.move_pointer(OUTPUT_WIDTH / 2, PROBE_HEIGHT / 2)?;
    devices.click()?;
    within("the click action to run", file_exists(&marker)).await?;
    app.stop().await
}

/// `cranky bar hide` takes the bar off the screen and `cranky bar show` brings back its frame, and
/// a command naming a bar that does not exist is refused and changes nothing.
async fn hides_and_shows_a_bar_by_command() -> Outcome {
    let (_devices, _config, mut app) = started().await?;
    let refused = app.command(&["bar", "hide", "nope"]).await?;
    ensure(
        || !refused.success(),
        || "an unknown bar was accepted".to_string(),
    )?;
    shown_by(&mut app, &["bar", "show"]).await?;
    hidden_by(&mut app, &["bar", "hide"]).await?;
    shown_by(&mut app, &["bar", "show"]).await?;
    hidden_by(&mut app, &["bar", "toggle", "main"]).await?;
    app.stop().await
}

/// Runs `args`, which must be accepted, and waits until the bar has left the screen.
async fn hidden_by(app: &mut RunningApp, args: &[&str]) -> Outcome {
    accepted(app, args).await?;
    app.until_bar_is_gone(PROBE, probe_height()?).await
}

/// Runs `args`, which must be accepted, and waits until the bar's frame is on screen.
async fn shown_by(app: &mut RunningApp, args: &[&str]) -> Outcome {
    accepted(app, args).await?;
    app.until_bar_shows(PROBE, probe_height()?).await
}

async fn accepted(app: &RunningApp, args: &[&str]) -> Outcome {
    let status = app.command(args).await?;
    ensure(
        || status.success(),
        || format!("{args:?} ended with {status}"),
    )
}

fn probe_height() -> Outcome<usize> {
    usize::try_from(PROBE_HEIGHT).map_err(|_| crate::support::Failure::new("height"))
}

async fn file_exists(path: &Path) {
    while !path.exists() {
        tokio::time::sleep(LOOK).await;
    }
}

async fn ends_on_sigterm() -> Outcome {
    let (_devices, _config, app) = started().await?;
    app.stop().await
}

async fn focuses_a_second_client() -> Outcome {
    let _devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let mut client = SecondClient::connect()?;
    client.map().await?;
    client
        .until("the window to get keyboard focus", State::focused)
        .await?;
    ensure_eq(
        "the window sway focused",
        &focus::focused_app_id().await?,
        &Some(APP_ID.to_string()),
    )
}

async fn delivers_a_key_to_the_focused_client() -> Outcome {
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let mut client = SecondClient::connect()?;
    client.map().await?;
    client
        .until("the window to get keyboard focus", State::focused)
        .await?;
    devices.press_key(KEY_ESCAPE)?;
    client
        .until("Escape to reach the window", SecondClient::key_was_pressed)
        .await?;
    ensure_eq(
        "the first key",
        &client.keys().first().map(|key| key.code),
        &Some(KEY_ESCAPE),
    )
}
