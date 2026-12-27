//! The pointer cursor on the sandbox's sway: the shape requests the app sends, read from its
//! `WAYLAND_DEBUG` log, as the pointer moves over a bar, a composited module, a popup and a panel.

use super::{OUTPUT_HEIGHT, OUTPUT_WIDTH};
use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::input::Devices;
use crate::support::{Outcome, ensure_eq, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

/// The values of `wp_cursor_shape_device_v1.shape`.
const DEFAULT: u32 = 1;
const POINTER: u32 = 4;
const WAIT_SHAPE: u32 = 6;
const GRABBING: u32 = 17;
const EW_RESIZE: u32 = 26;

const TOML: &str = "[bar.main]\nmodule = \"probe\"\nsize = 40\n";
const CSS: &str = ".root { width: 100%; height: 100%; background-color: #0000ff; }
.button { width: 100px; height: 40px; }
.slider { width: 200px; height: 40px; }
.busy { width: 100px; height: 40px; cursor: wait; }
.popped { width: 100px; height: 60px; background-color: #ffff00; }
.paneled { width: 200px; height: 100px; background-color: #ff00ff; }
";

const BUTTON: (u32, u32) = (50, 20);
const SLIDER: (u32, u32) = (200, 20);
const BUSY: (u32, u32) = (350, 20);
const MODULE: (u32, u32) = (500, 20);
const PLAIN: (u32, u32) = (900, 20);
/// Below the button, where its popup opens.
const POPUP: (u32, u32) = (50, 70);
/// In the panel, which opens below the start of the bar, clear of the popup.
const PANEL: (u32, u32) = (150, 120);

pub(super) fn cases() -> Vec<Case> {
    vec![case!(
        cursor::asks_for_the_shape_of_what_is_under_the_pointer
    )]
}

/// Every shape the app has asked for, in order.
pub(super) fn asked(app: &RunningApp) -> Vec<u32> {
    app.logged()
        .lines()
        .filter_map(|line| line.split("set_shape(").nth(1))
        .filter_map(|arguments| arguments.split(&[',', ')'][..]).nth(1))
        .filter_map(|shape| shape.trim().parse().ok())
        .collect()
}

/// Waits until the last shape asked for is `shape`.
async fn until_shape(app: &RunningApp, what: &str, shape: u32) -> Outcome {
    let seen = within(what, async {
        while asked(app).last() != Some(&shape) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    if seen.is_err() {
        return ensure_eq(what, &asked(app).last(), &Some(&shape));
    }
    Ok(())
}

async fn hover(
    devices: &mut Devices,
    app: &RunningApp,
    (spot, shape): ((u32, u32), u32),
) -> Outcome {
    devices.move_pointer(spot.0, spot.1)?;
    until_shape(app, &format!("the shape at {spot:?}"), shape).await
}

async fn wait_for_colour((x, y): (usize, usize), colour: Rgb) -> Outcome {
    while Screenshot::take().await?.pixel(x, y) != Some(colour) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

async fn until_painted(app: &RunningApp, spot: (u32, u32), colour: Rgb) -> Outcome {
    let point = (
        usize::try_from(spot.0).unwrap_or_default(),
        usize::try_from(spot.1).unwrap_or_default(),
    );
    let painted = within("the surface to be painted", wait_for_colour(point, colour)).await;
    painted.unwrap_or_else(|_| {
        ensure_eq(
            &format!("{spot:?} painted {colour:?}:\n{}", app.logged()),
            &0,
            &1,
        )
    })
}

async fn started() -> Outcome<(Devices, ConfigDir, RunningApp)> {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    // An earlier case may have left the pointer over where the bar is about to be.
    devices.move_pointer(640, 600)?;
    let config = ConfigDir::create_cursor(TOML, CSS)?;
    let app = RunningApp::start_with(&config, &[("WAYLAND_DEBUG", "1")])?;
    until_painted(&app, PLAIN, [0, 0, 255]).await?;
    until_painted(&app, PANEL, [255, 0, 255]).await?;
    Ok((devices, config, app))
}

async fn asks_for_the_shape_of_what_is_under_the_pointer() -> Outcome {
    let (mut devices, _config, app) = started().await?;
    for spot in [
        (BUTTON, POINTER),
        (SLIDER, EW_RESIZE),
        (BUSY, WAIT_SHAPE),
        (MODULE, POINTER),
        (PLAIN, DEFAULT),
        (PANEL, POINTER),
    ] {
        hover(&mut devices, &app, spot).await?;
    }
    sends_nothing_while_the_shape_holds(&mut devices, &app).await?;
    grabs_while_the_slider_is_dragged(&mut devices, &app).await?;
    points_over_the_popup(&mut devices, &app).await?;
    app.stop_cleanly().await
}

/// Motion within an element asks for nothing more.
async fn sends_nothing_while_the_shape_holds(devices: &mut Devices, app: &RunningApp) -> Outcome {
    // Through the arrow, so the wait for the hand is for this motion and not an earlier one.
    hover(devices, app, (PLAIN, DEFAULT)).await?;
    hover(devices, app, (BUTTON, POINTER)).await?;
    let before = asked(app).len();
    for offset in 1..10 {
        devices.move_pointer(BUTTON.0.saturating_add(offset), BUTTON.1)?;
    }
    hover(devices, app, (PLAIN, DEFAULT)).await?;
    ensure_eq(
        "requests for one change",
        &asked(app).len(),
        &before.saturating_add(1),
    )
}

async fn grabs_while_the_slider_is_dragged(devices: &mut Devices, app: &RunningApp) -> Outcome {
    hover(devices, app, (SLIDER, EW_RESIZE)).await?;
    devices.hold_button()?;
    until_shape(app, "the shape of a press on the slider", GRABBING).await?;
    devices.move_pointer(PLAIN.0, PLAIN.1)?;
    devices.release_button()?;
    until_shape(app, "the shape once released off the slider", DEFAULT).await
}

async fn points_over_the_popup(devices: &mut Devices, app: &RunningApp) -> Outcome {
    hover(devices, app, (BUTTON, POINTER)).await?;
    devices.click()?;
    until_painted(app, POPUP, [255, 255, 0]).await?;
    hover(devices, app, (PLAIN, DEFAULT)).await?;
    hover(devices, app, (POPUP, POINTER)).await
}
