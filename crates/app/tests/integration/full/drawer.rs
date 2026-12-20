//! The quick-settings drawer of `examples/drawer`, in Lua and in Rhai: the example's own files on
//! the real app, a button in the top bar opening a drawer on the right edge that Escape and the
//! same button close, and a click outside both.

use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::input::{Devices, KEY_ESCAPE};
use crate::support::{Failure, Outcome, ensure, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

/// The colours of the example's style sheet: the button, the button while the drawer is shown,
/// and the drawer's background.
const BUTTON: Rgb = [0x7a, 0xa2, 0xf7];
const PRESSED: Rgb = [0xbb, 0x9a, 0xf7];
const DRAWER: Rgb = [0x24, 0x28, 0x3b];

/// The size of the sandbox's only output.
const OUTPUT_WIDTH: u32 = 1280;
const OUTPUT_HEIGHT: u32 = 720;

/// How long a wait sleeps between two looks, and how long a drawer must stay away to count as
/// closed for good.
const LOOK: Duration = Duration::from_millis(20);
const STAYS_CLOSED: Duration = Duration::from_secs(1);

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(drawer::lua_opens_on_the_button_and_closes_on_escape),
        case!(drawer::rhai_opens_on_the_button_and_closes_on_escape),
        case!(drawer::lua_toggle_closes_an_open_drawer),
        case!(drawer::rhai_toggle_closes_an_open_drawer),
        case!(drawer::lua_closes_on_a_click_outside),
        case!(drawer::rhai_closes_on_a_click_outside),
    ]
}

async fn lua_opens_on_the_button_and_closes_on_escape() -> Outcome {
    opens_and_closes_on_escape("lua").await
}

async fn rhai_opens_on_the_button_and_closes_on_escape() -> Outcome {
    opens_and_closes_on_escape("rhai").await
}

async fn lua_toggle_closes_an_open_drawer() -> Outcome {
    toggle_closes("lua").await
}

async fn rhai_toggle_closes_an_open_drawer() -> Outcome {
    toggle_closes("rhai").await
}

async fn lua_closes_on_a_click_outside() -> Outcome {
    closes_on_a_click_outside("lua").await
}

async fn rhai_closes_on_a_click_outside() -> Outcome {
    closes_on_a_click_outside("rhai").await
}

/// The example of `language` running, its button on screen and its drawer not.
async fn started(language: &str) -> Outcome<(Devices, RunningApp)> {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let config = ConfigDir::from_example(language)?;
    let app = RunningApp::start(&config)?;
    within("the button to be painted", button(BUTTON)).await??;
    ensure_hidden(&app).await?;
    Ok((devices, app))
}

/// A click on the button opens the drawer and paints the button pressed; Escape hides it again.
async fn opens_and_closes_on_escape(language: &str) -> Outcome {
    let (mut devices, app) = started(language).await?;
    click_button(&mut devices, BUTTON).await?;
    opened(&app).await?;
    devices.press_key(KEY_ESCAPE)?;
    closed("Escape to close the drawer", &app).await?;
    app.stop().await
}

/// The same button closes an open drawer, and it stays closed.
async fn toggle_closes(language: &str) -> Outcome {
    let (mut devices, app) = started(language).await?;
    click_button(&mut devices, BUTTON).await?;
    opened(&app).await?;
    click_button(&mut devices, PRESSED).await?;
    closed("the toggle to close the drawer", &app).await?;
    stays_closed(&app).await?;
    app.stop().await
}

/// A click on the empty desktop, outside the top bar and the drawer, closes an open drawer, and
/// it stays closed.
async fn closes_on_a_click_outside(language: &str) -> Outcome {
    let (mut devices, app) = started(language).await?;
    click_button(&mut devices, BUTTON).await?;
    opened(&app).await?;
    devices.move_pointer(100, OUTPUT_HEIGHT / 2)?;
    devices.click()?;
    closed("a click outside to close the drawer", &app).await?;
    stays_closed(&app).await?;
    app.stop().await
}

/// The button looks released and the drawer does not come back.
async fn stays_closed(app: &RunningApp) -> Outcome {
    within("the button to look released", button(BUTTON)).await??;
    tokio::time::sleep(STAYS_CLOSED).await;
    ensure_hidden(app).await
}

/// Waits until the drawer has left the screen.
async fn closed(what: &str, app: &RunningApp) -> Outcome {
    within(what, drawer_gone())
        .await?
        .map_err(|failure| with_log(&failure, app))
}

/// Waits until the drawer is on screen and the button is painted pressed.
async fn opened(app: &RunningApp) -> Outcome {
    within("the drawer to open", drawer_shown())
        .await?
        .map_err(|failure| with_log(&failure, app))?;
    within("the button to look pressed", button(PRESSED)).await??;
    Ok(())
}

async fn drawer_shown() -> Outcome {
    while Screenshot::take().await?.bounds_of(DRAWER).is_none() {
        tokio::time::sleep(LOOK).await;
    }
    Ok(())
}

/// Clicks the middle of the button, which is painted `colour`.
async fn click_button(devices: &mut Devices, colour: Rgb) -> Outcome {
    let (left, top, right, bottom) = within("the button to be painted", button(colour)).await??;
    devices.move_pointer(centre(left, right)?, centre(top, bottom)?)?;
    devices.click()
}

fn centre(low: usize, high: usize) -> Outcome<u32> {
    let middle = low.saturating_add(high).checked_div(2).unwrap_or(0);
    u32::try_from(middle).map_err(|_| Failure::new("a coordinate beyond u32"))
}

/// The box of the pixels painted `colour`, once there is one.
async fn button(colour: Rgb) -> Outcome<(usize, usize, usize, usize)> {
    loop {
        if let Some(bounds) = Screenshot::take().await?.bounds_of(colour) {
            return Ok(bounds);
        }
        tokio::time::sleep(LOOK).await;
    }
}

async fn drawer_gone() -> Outcome {
    while Screenshot::take().await?.bounds_of(DRAWER).is_some() {
        tokio::time::sleep(LOOK).await;
    }
    Ok(())
}

/// Fails, with the app's log, unless no pixel of the drawer is on screen.
async fn ensure_hidden(app: &RunningApp) -> Outcome {
    let screenshot = Screenshot::take().await?;
    ensure(
        || screenshot.bounds_of(DRAWER).is_none(),
        || format!("the drawer is on screen\n{}", app.logged()),
    )
}

fn with_log(failure: &Failure, app: &RunningApp) -> Failure {
    Failure::new(format!("{failure}\n{}", app.logged()))
}
