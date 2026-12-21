//! Another cranky bar keeps its input while a bar that lists `click_outside` is open: the
//! backdrop sits under every bar, so a click on the other bar runs its action and the drawer stays,
//! while a click on the desktop still closes it. With `click_other_bar` that same click also
//! closes the drawer, and the click still reaches the other bar.

use super::{PROBE, PROBE_HEIGHT, accepted, file_exists, probe_height};
use crate::app::RunningApp;
use crate::app::config::{ConfigDir, HOVER};
use crate::cases::{Case, case};
use crate::input::Devices;
use crate::support::{Failure, Outcome, ensure, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

/// The colour of the drawer's panel.
const PANEL: Rgb = [0x24, 0x28, 0x3b];

/// The size of the sandbox's only output.
const OUTPUT_WIDTH: u32 = 1280;
const OUTPUT_HEIGHT: u32 = 720;

/// How long a wait sleeps between two looks, and how long the drawer must stay for the check that
/// it was not dismissed to mean something.
const LOOK: Duration = Duration::from_millis(20);
const STAYS: Duration = Duration::from_millis(800);

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(other_bars::a_click_on_another_bar_leaves_a_click_outside_drawer_open),
        case!(other_bars::hover_and_scroll_reach_another_bar_while_a_drawer_is_open),
        case!(other_bars::a_click_on_another_bar_closes_a_click_other_bar_drawer),
    ]
}

/// The app on two bars with the drawer shown, and the devices to click with.
async fn started(dismiss: &[&str]) -> Outcome<(Devices, ConfigDir, RunningApp)> {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let config = ConfigDir::create_with_drawer((PROBE, PROBE_HEIGHT), PANEL, dismiss)?;
    let mut app = RunningApp::start(&config)?;
    app.until_bar_shows(PROBE, probe_height()?).await?;
    accepted(&app, &["bar", "show", "drawer"]).await?;
    within("the drawer to open", panel_bounds())
        .await?
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    Ok((devices, config, app))
}

/// A click on the other bar runs its action and the drawer stays; a click inside the drawer leaves
/// it; a click on the desktop closes it.
async fn a_click_on_another_bar_leaves_a_click_outside_drawer_open() -> Outcome {
    let (mut devices, config, app) = started(&["click_outside"]).await?;
    devices.move_pointer(OUTPUT_WIDTH / 4, PROBE_HEIGHT / 2)?;
    devices.click()?;
    within(
        "the click action of the other bar",
        file_exists(&config.marker()),
    )
    .await?;
    drawer_stays(&app).await?;
    let (left, top, _, _) = panel_bounds().await?;
    devices.move_pointer(
        pixel(left)?.saturating_add(2),
        pixel(top)?.saturating_add(2),
    )?;
    devices.click()?;
    drawer_stays(&app).await?;
    devices.move_pointer(100, OUTPUT_HEIGHT / 2)?;
    devices.click()?;
    within("a click on the desktop to close the drawer", panel_gone())
        .await?
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    app.stop_cleanly().await
}

/// The pointer over the other bar paints its hover style, and the wheel runs its scroll action,
/// while the drawer stays.
async fn hover_and_scroll_reach_another_bar_while_a_drawer_is_open() -> Outcome {
    let (mut devices, config, app) = started(&["click_outside"]).await?;
    // The entering move only puts the pointer on the bar; the next one is the motion that hovers.
    devices.move_pointer(OUTPUT_WIDTH / 4, PROBE_HEIGHT / 2)?;
    devices.move_pointer(OUTPUT_WIDTH / 4 + 4, PROBE_HEIGHT / 2)?;
    within("the hover style of the other bar", hovered())
        .await?
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    devices.scroll()?;
    within(
        "the scroll action of the other bar",
        file_exists(&config.scrolled_marker()),
    )
    .await?;
    drawer_stays(&app).await?;
    app.stop_cleanly().await
}

async fn hovered() -> Outcome {
    while Screenshot::take().await?.bounds_of(HOVER).is_none() {
        tokio::time::sleep(LOOK).await;
    }
    Ok(())
}

/// With `click_other_bar` the same click runs the other bar's action and closes the drawer.
async fn a_click_on_another_bar_closes_a_click_other_bar_drawer() -> Outcome {
    let (mut devices, config, app) = started(&["click_outside", "click_other_bar"]).await?;
    devices.move_pointer(OUTPUT_WIDTH / 4, PROBE_HEIGHT / 2)?;
    devices.click()?;
    within(
        "the click action of the other bar",
        file_exists(&config.marker()),
    )
    .await?;
    within(
        "the click on the other bar to close the drawer",
        panel_gone(),
    )
    .await?
    .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    app.stop_cleanly().await
}

/// Fails, with the app's log, if the drawer left the screen within `STAYS`.
async fn drawer_stays(app: &RunningApp) -> Outcome {
    tokio::time::sleep(STAYS).await;
    let screenshot = Screenshot::take().await?;
    ensure(
        || screenshot.bounds_of(PANEL).is_some(),
        || format!("the drawer was dismissed\n{}", app.logged()),
    )
}

fn pixel(value: usize) -> Outcome<u32> {
    u32::try_from(value).map_err(|_| Failure::new("a coordinate beyond u32"))
}

async fn panel_bounds() -> Outcome<(usize, usize, usize, usize)> {
    loop {
        if let Some(bounds) = Screenshot::take().await?.bounds_of(PANEL) {
            return Ok(bounds);
        }
        tokio::time::sleep(LOOK).await;
    }
}

async fn panel_gone() -> Outcome {
    while Screenshot::take().await?.bounds_of(PANEL).is_some() {
        tokio::time::sleep(LOOK).await;
    }
    Ok(())
}
