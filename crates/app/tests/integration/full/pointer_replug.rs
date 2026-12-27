//! The only pointer of the sandbox's seat, removed and added again: the app, whose `WAYLAND_DEBUG`
//! log says when its seat lost it, answers the new one.

use super::cursor::asked;
use super::{OUTPUT_HEIGHT, OUTPUT_WIDTH, PROBE, PROBE_HEIGHT, file_exists, probe_height};
use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::input::Devices;
use crate::support::{Failure, Outcome, within};
use crate::wayland::sway;
use std::time::Duration;

/// `pointer` in `wp_cursor_shape_device_v1.shape`.
const HAND: u32 = 4;

pub(super) fn cases() -> Vec<Case> {
    vec![case!(pointer_replug::answers_a_pointer_plugged_back)]
}

/// How many times the app has asked for the hand.
fn hands(app: &RunningApp) -> usize {
    asked(app).iter().filter(|shape| **shape == HAND).count()
}

/// Moves the pointer about over the bar until the app has asked for the hand more than `before`
/// times. It moves more than once because the app may not have its new pointer yet.
async fn nudge_until_hand(devices: &mut Devices, app: &RunningApp, before: usize) -> Outcome {
    for x in [OUTPUT_WIDTH / 2, OUTPUT_WIDTH / 4].into_iter().cycle() {
        if hands(app) > before {
            break;
        }
        devices.move_pointer(x, PROBE_HEIGHT / 2)?;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

/// [`nudge_until_hand`], within the deadline of a wait; a failure carries the app's log.
async fn hover_until_hand(devices: &mut Devices, app: &RunningApp, before: usize) -> Outcome {
    let hovered = within(
        "the hand over the bar",
        nudge_until_hand(devices, app, before),
    )
    .await;
    hovered
        .and_then(|nudged| nudged)
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))
}

async fn until_logged(app: &RunningApp, line: &str) -> Outcome {
    within(&format!("the app to log `{line}`"), async {
        while !app.logged().contains(line) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
}

async fn answers_a_pointer_plugged_back() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let config = ConfigDir::create(PROBE, PROBE_HEIGHT)?;
    let mut app = RunningApp::start_with(&config, &[("WAYLAND_DEBUG", "1")])?;
    app.until_bar_shows(PROBE, probe_height()?).await?;
    hover_until_hand(&mut devices, &app, 0).await?;

    drop(devices);
    until_logged(&app, ".capabilities, (0)").await?;
    let before = hands(&app);
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;

    hover_until_hand(&mut devices, &app, before).await?;
    devices.click()?;
    within("the click action to run", file_exists(&config.marker())).await?;
    app.stop_cleanly().await
}
