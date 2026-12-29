//! The full app and the input and clients around it: the real `cranky` on the sandbox's sway,
//! with the script module of a configuration a case wrote, clicked, and made to lose focus.
//!
//! Hyprland is not in the sandbox, so what needs it (the workspace module, `focused` rules) stays
//! unit-tested with fakes.

mod bars;
mod check;
mod click_trace;
mod composite;
mod cursor;
mod drawer;
mod instance;
mod notifications_popup;
mod other_bars;
mod pointer_replug;
mod quick_actions;
mod show_hide;
mod shutdown;
mod stats;
mod store;
mod surface_input;
mod surfaces;
mod toasts;

use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::client::state::State;
use crate::client::{APP_ID, SecondClient, focus};
use crate::input::{Devices, KEY_ESCAPE};
use crate::support::{Context, Outcome, ensure, ensure_eq, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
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
    let mut cases = vec![
        case!(full::shows_a_script_module),
        case!(full::runs_the_click_action_of_a_module),
        case!(full::leaves_no_process_of_a_dropped_app),
        case!(full::hides_and_shows_a_bar_by_command),
        case!(full::hides_a_bar_on_escape),
        case!(full::hides_a_bar_on_a_click_outside),
        case!(full::fades_a_bar_out_and_in),
        case!(full::focuses_a_second_client),
        case!(full::delivers_a_key_to_the_focused_client),
        case!(full::opens_the_calendar_beside_a_left_bar),
    ];
    cases.extend(submodule_cases());
    cases
}

/// The cases of the files under this one.
fn submodule_cases() -> Vec<Case> {
    let mut cases = drawer::cases();
    cases.extend(bars::cases());
    cases.extend(check::cases());
    cases.extend(composite::cases());
    cases.extend(cursor::cases());
    cases.extend(other_bars::cases());
    cases.extend(pointer_replug::cases());
    cases.extend(quick_actions::cases());
    cases.extend(show_hide::cases());
    cases.extend(instance::cases());
    cases.extend(shutdown::cases());
    cases.extend(stats::cases());
    cases.extend(store::cases());
    cases.extend(surface_input::cases());
    cases.extend(surfaces::cases());
    cases.extend(toasts::cases());
    cases.extend(notifications_popup::cases());
    cases
}

/// Starts the app on a probe configuration and waits for its first frame.
async fn started() -> Outcome<(Devices, ConfigDir, RunningApp)> {
    started_with(&[]).await
}

/// [`started`], with `envs` added to the app's environment.
async fn started_with(envs: &[(&str, &str)]) -> Outcome<(Devices, ConfigDir, RunningApp)> {
    // The sway is shared, and an earlier case may have left it at another scale.
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    // The seat needs its devices before the app binds it.
    let devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let config = ConfigDir::create(PROBE, PROBE_HEIGHT)?;
    ensure_no_probe_bar().await?;
    let mut app = RunningApp::start_with(&config, envs)?;
    app.until_bar_shows(PROBE, probe_height()?).await?;
    Ok((devices, config, app))
}

/// Fails if a probe bar is already on screen, which would pass for the first frame of the app
/// about to start and take the clicks meant for it.
async fn ensure_no_probe_bar() -> Outcome {
    let stale = Screenshot::take()
        .await?
        .shows_bar(PROBE, probe_height()?)?;
    ensure(
        || !stale,
        || "an earlier app's bar is still on screen".to_string(),
    )
}

/// `started` returns only once a screenshot shows the module's colour, so reaching its end is
/// the proof; the app is killed when it drops.
async fn shows_a_script_module() -> Outcome {
    started().await.map(|_| ())
}

/// A click on the bar runs the module's action. A failure says how far the click got, which the
/// app's debug log tells; a pass holds that log to the last stage, so that a reworded log line
/// cannot make a later failure name the wrong one.
async fn runs_the_click_action_of_a_module() -> Outcome {
    let (mut devices, config, mut app) = started_with(&[("RUST_LOG", "debug")]).await?;
    let marker = config.marker();
    ensure(
        || !marker.exists(),
        || "the marker exists before the click".to_string(),
    )?;
    devices.move_pointer(OUTPUT_WIDTH / 2, PROBE_HEIGHT / 2)?;
    devices.click()?;
    within("the click action to run", file_exists(&marker))
        .await
        .map_err(|failure| click_trace::explain(&failure, &app.logged()))?;
    let status = app.stop().await?;
    click_trace::ensure_complete(status, &app.logged())
}

/// Dropping an app returns once its process is gone, so that the next case finds nothing of it.
async fn leaves_no_process_of_a_dropped_app() -> Outcome {
    let (_devices, _config, app) = started().await?;
    let pid = app.pid().context("the app has no process id")?;
    drop(app);
    let process = std::path::PathBuf::from(format!("/proc/{pid}"));
    ensure(
        || !process.exists(),
        || format!("process {pid} outlived the drop of its app"),
    )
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
    app.stop_cleanly().await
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

pub(super) async fn accepted(app: &RunningApp, args: &[&str]) -> Outcome {
    let status = app.command(args).await?;
    ensure(
        || status.success(),
        || format!("{args:?} ended with {status}\n{}", app.logged()),
    )
}

pub(super) fn probe_height() -> Outcome<usize> {
    usize::try_from(PROBE_HEIGHT).map_err(|_| crate::support::Failure::new("height"))
}

pub(super) async fn file_exists(path: &Path) {
    while !path.exists() {
        tokio::time::sleep(LOOK).await;
    }
}

/// A bar with an exclusive keyboard that lists `escape` takes the keyboard when it is shown, and
/// Escape unmaps it; shown again by command it is mapped once more.
async fn hides_a_bar_on_escape() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let config = ConfigDir::create_drawer(PROBE, PROBE_HEIGHT)?;
    let mut app = RunningApp::start(&config)?;
    app.until_bar_shows(PROBE, probe_height()?).await?;
    devices.press_key(KEY_ESCAPE)?;
    within(
        "Escape to hide the bar",
        app.until_bar_is_gone(PROBE, probe_height()?),
    )
    .await??;
    shown_by(&mut app, &["bar", "show"]).await?;
    app.stop_cleanly().await
}

/// A bar that fades is hidden and shown by command, twice: each show is seen at the module's exact
/// colour, so every surface ends opaque, and the second round reuses the alpha objects, which the
/// compositor would kill the app over if it were asked for another.
async fn fades_a_bar_out_and_in() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let config = ConfigDir::create_fade(PROBE, PROBE_HEIGHT)?;
    let mut app = RunningApp::start(&config)?;
    app.until_bar_shows(PROBE, probe_height()?).await?;
    for _ in 0..2 {
        hidden_by(&mut app, &["bar", "hide"]).await?;
        shown_by(&mut app, &["bar", "show"]).await?;
    }
    app.stop_cleanly().await
}

/// A click on a bar that lists `click_outside` runs its action and leaves it on screen (its
/// backdrop is under it); a click elsewhere on the output, the empty desktop, hides it, and the
/// backdrop is mapped again each time the bar is shown.
async fn hides_a_bar_on_a_click_outside() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let config = ConfigDir::create_click_outside(PROBE, PROBE_HEIGHT)?;
    let mut app = RunningApp::start(&config)?;
    app.until_bar_shows(PROBE, probe_height()?).await?;
    clicks_on_the_bar_keep_it(&mut app, &mut devices, &config).await?;
    click_outside(&mut app, &mut devices).await?;
    shown_by(&mut app, &["bar", "show"]).await?;
    click_outside(&mut app, &mut devices).await?;
    app.stop_cleanly().await
}

/// A click on the bar runs its action and leaves it on screen.
async fn clicks_on_the_bar_keep_it(
    app: &mut RunningApp,
    devices: &mut Devices,
    config: &ConfigDir,
) -> Outcome {
    devices.move_pointer(OUTPUT_WIDTH / 2, PROBE_HEIGHT / 2)?;
    devices.click()?;
    within("the click action to run", file_exists(&config.marker())).await?;
    app.until_bar_shows(PROBE, probe_height()?).await
}

/// Clicks the middle of the output, below the bar, and waits until the bar has left the screen.
async fn click_outside(app: &mut RunningApp, devices: &mut Devices) -> Outcome {
    devices.move_pointer(OUTPUT_WIDTH / 2, OUTPUT_HEIGHT / 2)?;
    devices.click()?;
    within(
        "a click outside to hide the bar",
        app.until_bar_is_gone(PROBE, probe_height()?),
    )
    .await??;
    Ok(())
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

/// The colour of the calendar's background, from `assets/styles/calendar.css`.
const CALENDAR: Rgb = [0x0c, 0x0c, 0x0d];

/// The width of the left bar the calendar opens from.
const LEFT_BAR_WIDTH: u32 = 100;

/// A click on the clock of a left bar opens its calendar beside the bar, not below it, and the
/// whole popup stays inside the output.
async fn opens_the_calendar_beside_a_left_bar() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let config = ConfigDir::create_with_clock_on_the_left(PROBE, LEFT_BAR_WIDTH)?;
    let mut app = RunningApp::start(&config)?;
    within(
        "the left bar to show",
        app.until_side_bar_shows(PROBE, LEFT_BAR_WIDTH),
    )
    .await??;
    // The clock is a module of its own: click it only once its text is over the bar.
    within("the clock to be painted", clock_painted()).await??;
    // A vertical bar stacks the clock's lines in a narrow column at the bar's start.
    devices.move_pointer(8, 8)?;
    devices.click()?;
    let opened = within("the calendar to open", calendar_bounds()).await;
    let bounds = opened
        .and_then(|found| found)
        .map_err(|failure| crate::support::Failure::new(format!("{failure}\n{}", app.logged())))?;
    ensure_beside_the_bar(bounds)?;
    app.stop_cleanly().await
}

/// Fails unless `bounds`, the calendar's box, is right of the left bar and inside the output.
fn ensure_beside_the_bar(bounds: (usize, usize, usize, usize)) -> Outcome {
    let (left, top, right, bottom) = bounds;
    let (width, height) = (pixels(OUTPUT_WIDTH)?, pixels(OUTPUT_HEIGHT)?);
    let bar = pixels(LEFT_BAR_WIDTH)?;
    ensure(
        || left >= bar,
        || format!("the calendar starts at x {left}, inside the {bar} wide bar"),
    )?;
    ensure(
        || right < width && bottom < height && top < bottom,
        || format!("the calendar {bounds:?} is not inside the {width}x{height} output"),
    )
}

/// Waits until something is painted over the top of the left bar, where the clock sits.
async fn clock_painted() -> Outcome {
    let corner = (pixels(LEFT_BAR_WIDTH)?, 16);
    while !Screenshot::take().await?.paints_over(PROBE, corner) {
        tokio::time::sleep(LOOK).await;
    }
    Ok(())
}

/// `value` as a count of pixels.
fn pixels(value: u32) -> Outcome<usize> {
    usize::try_from(value).map_err(|_| crate::support::Failure::new("a size beyond usize"))
}

/// The box of the calendar's background on screen, once it is there.
async fn calendar_bounds() -> Outcome<(usize, usize, usize, usize)> {
    loop {
        let bounds = Screenshot::take().await?.bounds_of(CALENDAR);
        if let Some(found) = bounds {
            return Ok(found);
        }
        tokio::time::sleep(LOOK).await;
    }
}
