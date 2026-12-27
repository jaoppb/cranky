//! The built-in `notifications` item on the sandbox's sway: a click opens the popup with the
//! embedded list, the close chip of an entry dismisses it and a left click on a row runs its
//! default action, also once its toast ran out.

use super::{OUTPUT_HEIGHT, OUTPUT_WIDTH};
use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::input::Devices;
use crate::notifications::client::{Client, Note};
use crate::support::{Context, Failure, Outcome, ensure_eq, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

/// The band of an entry of normal urgency, `--fg` of `base.css`.
const BAND: Rgb = [0xe6, 0xe3, 0xdc];
/// The thickness of the bar, below which only the popup paints.
const BAR: usize = 40;
/// How far down the popup can reach on the output of the sandbox.
const ROWS: usize = 720;
const LOOK: Duration = Duration::from_millis(50);

const CONFIG: &str = r#"[notifications]
enabled = true

[surface.main]
module = "bar"
height = 40

[surface.main.options]
left = []
center = []
right = ["notifications"]
"#;

/// A surface for the toasts, added to [`CONFIG`], below the bar.
const TOASTS: &str = r#"
[surface.toasts]
module = "notification_toasts"
anchor = "top_right"
width = 360
height = "auto"
margin = { top = 50, right = 0, bottom = 0, left = 0 }
layer = "overlay"
input = "drawn"
visible = false
"#;

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(notifications_popup::a_click_opens_the_list_and_the_close_chip_dismisses),
        case!(notifications_popup::a_click_on_a_row_runs_its_action_after_its_toast_ran_out),
    ]
}

/// The last pixel of the first band under the bar, as `(x, y)` of the middle of its rows.
fn band_end(shot: &Screenshot) -> Option<(usize, usize)> {
    let width = usize::try_from(OUTPUT_WIDTH).ok()?;
    let height = usize::try_from(OUTPUT_HEIGHT).ok()?;
    let is_band = |x, y| shot.pixel(x, y) == Some(BAND);
    let top = (BAR..height).find(|&y| (0..width).filter(|&x| is_band(x, y)).count() > 200)?;
    let end = (0..width).rev().find(|&x| is_band(x, top))?;
    Some((end, top.saturating_add(11)))
}

async fn first_listed() -> Outcome<(usize, usize)> {
    loop {
        let shot = Screenshot::take().await?;
        if let Some(end) = band_end(&shot) {
            return Ok(end);
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// Waits for the popup to show the band of an entry, and says where it ends.
async fn until_listed(app: &RunningApp) -> Outcome<(usize, usize)> {
    within("the popup to list an entry", first_listed())
        .await
        .and_then(|end| end)
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))
}

/// The app on `config`, once it has the name.
async fn started(config: &str) -> Outcome<(ConfigDir, RunningApp, Client)> {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let client = Client::connect().await?;
    client.until_free().await?;
    let config = ConfigDir::create_painted(config, "")?;
    let app = RunningApp::start(&config)?;
    client.until_owned().await?;
    Ok((config, app, client))
}

/// Clicks the bar item, which opens the popup.
async fn open_popup(devices: &mut Devices) -> Outcome {
    // The item gets the state on its own; a click before that opens an empty popup.
    tokio::time::sleep(Duration::from_secs(1)).await;
    devices.move_pointer(OUTPUT_WIDTH.saturating_sub(16), 20)?;
    devices.click()
}

async fn a_click_opens_the_list_and_the_close_chip_dismisses() -> Outcome {
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let (_config, app, mut client) = started(CONFIG).await?;
    let id = client.notify(Note::new("listed").lasting(60_000)).await?;
    open_popup(&mut devices).await?;
    let (end, middle) = until_listed(&app).await?;
    let chip = u32::try_from(end.saturating_sub(16)).context("column")?;
    devices.move_pointer(chip, u32::try_from(middle).context("row")?)?;
    devices.click()?;
    ensure_eq("the close", &client.closed().await?, &(id, 2))?;
    app.stop_cleanly().await
}

/// Waits for no band to be on screen.
async fn until_unlisted() -> Outcome {
    while band_end(&Screenshot::take().await?).is_some() {
        tokio::time::sleep(LOOK).await;
    }
    Ok(())
}

/// Sends a notification with a default action and waits for its toast to come and go.
async fn toasted_and_gone(app: &RunningApp, client: &Client) -> Outcome<u32> {
    let note = Note::new("listed").offering(&["default"]);
    let id = client.notify(note.lasting(1500)).await?;
    until_listed(app).await?;
    within("the toast to run out", until_unlisted()).await??;
    Ok(id)
}

/// Clicks the first row of the open list: the light band over it is the card's header.
async fn click_the_first_row(app: &RunningApp, devices: &mut Devices) -> Outcome {
    let (end, middle) = until_listed(app).await?;
    let column = end.saturating_sub(150);
    let shot = Screenshot::take().await?;
    let below = (middle..ROWS).find(|&y| shot.pixel(column, y) != Some(BAND));
    let row = below.context("the end of the header")?.saturating_add(30);
    let column = u32::try_from(column).context("column")?;
    devices.move_pointer(column, u32::try_from(row).context("row")?)?;
    devices.click()
}

async fn a_click_on_a_row_runs_its_action_after_its_toast_ran_out() -> Outcome {
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let config = format!("{CONFIG}{TOASTS}");
    let (_config, app, mut client) = started(&config).await?;
    let id = toasted_and_gone(&app, &client).await?;
    open_popup(&mut devices).await?;
    click_the_first_row(&app, &mut devices).await?;
    let told = client.invoked().await?;
    ensure_eq("the action", &told, &(id, "default".to_owned()))?;
    app.stop_cleanly().await
}
