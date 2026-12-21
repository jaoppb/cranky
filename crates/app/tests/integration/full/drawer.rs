//! The quick-settings drawer of `examples/drawer`, in Lua and in Rhai: the example's own files on
//! the real app, a button in the top bar opening a drawer on the right edge that leaves the keyboard
//! with the focused window, and that the same button and a click outside both close.

use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::client::state::State;
use crate::client::{APP_ID, SecondClient, focus};
use crate::input::{Devices, KEY_ESCAPE};
use crate::support::{Failure, Outcome, ensure, ensure_eq, within};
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
        case!(drawer::lua_leaves_the_keyboard_with_the_focused_window),
        case!(drawer::rhai_leaves_the_keyboard_with_the_focused_window),
        case!(drawer::lua_toggle_closes_an_open_drawer),
        case!(drawer::rhai_toggle_closes_an_open_drawer),
        case!(drawer::lua_toggle_closes_with_click_other_bar),
        case!(drawer::rhai_toggle_closes_with_click_other_bar),
        case!(drawer::lua_closes_on_a_click_outside),
        case!(drawer::rhai_closes_on_a_click_outside),
    ]
}

async fn lua_leaves_the_keyboard_with_the_focused_window() -> Outcome {
    leaves_the_keyboard_with_the_window("lua").await
}

async fn rhai_leaves_the_keyboard_with_the_focused_window() -> Outcome {
    leaves_the_keyboard_with_the_window("rhai").await
}

async fn lua_toggle_closes_an_open_drawer() -> Outcome {
    toggle_closes("lua").await
}

async fn rhai_toggle_closes_an_open_drawer() -> Outcome {
    toggle_closes("rhai").await
}

async fn lua_toggle_closes_with_click_other_bar() -> Outcome {
    toggle_closes_with_click_other_bar("lua").await
}

async fn rhai_toggle_closes_with_click_other_bar() -> Outcome {
    toggle_closes_with_click_other_bar("rhai").await
}

async fn lua_closes_on_a_click_outside() -> Outcome {
    closes_on_a_click_outside("lua").await
}

async fn rhai_closes_on_a_click_outside() -> Outcome {
    closes_on_a_click_outside("rhai").await
}

/// The example of `language` running, its button on screen and its drawer not.
async fn started(language: &str) -> Outcome<(Devices, RunningApp)> {
    started_on(ConfigDir::from_example(language)?).await
}

/// The example `config` running, its button on screen and its drawer not.
async fn started_on(config: ConfigDir) -> Outcome<(Devices, RunningApp)> {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let app = RunningApp::start(&config)?;
    within("the button to be painted", button(BUTTON)).await??;
    ensure_hidden(&app).await?;
    Ok((devices, app))
}

/// A window keeps the keyboard while the drawer is open: Escape reaches the window, the drawer
/// stays, and a click outside closes it.
async fn leaves_the_keyboard_with_the_window(language: &str) -> Outcome {
    let (mut devices, app) = started(language).await?;
    let mut client = focused_window().await?;
    open_drawer(&mut devices, &app).await?;
    window_gets_escape(&mut devices, &mut client).await?;
    drawer_stays_and_window_keeps_focus(&app).await?;
    click_outside(&mut devices, &app).await?;
    app.stop_cleanly().await
}

/// A click on the button opens the drawer and paints the button pressed.
async fn open_drawer(devices: &mut Devices, app: &RunningApp) -> Outcome {
    click_button(devices, BUTTON).await?;
    opened(app).await
}

/// A click on the empty desktop, outside the top bar and the drawer, closes the drawer.
async fn click_outside(devices: &mut Devices, app: &RunningApp) -> Outcome {
    devices.move_pointer(100, OUTPUT_HEIGHT / 2)?;
    devices.click()?;
    closed("a click outside to close the drawer", app).await
}

/// The drawer is still on screen and sway still focuses the window.
async fn drawer_stays_and_window_keeps_focus(app: &RunningApp) -> Outcome {
    ensure_shown(app).await?;
    ensure_eq(
        "the window sway focused",
        &focus::focused_app_id().await?,
        &Some(APP_ID.to_string()),
    )
}

/// A mapped window that holds the keyboard focus.
async fn focused_window() -> Outcome<SecondClient> {
    let mut client = SecondClient::connect()?;
    client.map().await?;
    client
        .until("the window to get keyboard focus", State::focused)
        .await?;
    Ok(client)
}

/// Presses Escape and waits for the window to receive it as its first key.
async fn window_gets_escape(devices: &mut Devices, client: &mut SecondClient) -> Outcome {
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

/// The same button closes an open drawer, and it stays closed.
async fn toggle_closes(language: &str) -> Outcome {
    let (mut devices, app) = started(language).await?;
    click_button(&mut devices, BUTTON).await?;
    opened(&app).await?;
    click_button(&mut devices, PRESSED).await?;
    closed("the toggle to close the drawer", &app).await?;
    stays_closed(&app).await?;
    app.stop_cleanly().await
}

/// The drawer lists `click_other_bar` too: the click on the toggle that closes it lands on the
/// toggle, which must not open it again.
async fn toggle_closes_with_click_other_bar(language: &str) -> Outcome {
    let config =
        ConfigDir::from_example_dismissing(language, "\"click_outside\", \"click_other_bar\"")?;
    let (mut devices, app) = started_on(config).await?;
    click_button(&mut devices, BUTTON).await?;
    opened(&app).await?;
    click_button(&mut devices, PRESSED).await?;
    closed("the toggle to close the drawer", &app).await?;
    stays_closed(&app).await?;
    app.stop_cleanly().await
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
    app.stop_cleanly().await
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

/// Fails, with the app's log, unless a pixel of the drawer is on screen.
async fn ensure_shown(app: &RunningApp) -> Outcome {
    let screenshot = Screenshot::take().await?;
    ensure(
        || screenshot.bounds_of(DRAWER).is_some(),
        || format!("the drawer is not on screen\n{}", app.logged()),
    )
}

fn with_log(failure: &Failure, app: &RunningApp) -> Failure {
    Failure::new(format!("{failure}\n{}", app.logged()))
}
