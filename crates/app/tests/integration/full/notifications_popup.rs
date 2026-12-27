//! The built-in `notifications` item on the sandbox's sway: a click opens the popup with the
//! embedded list, and the close chip of an entry dismisses it.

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

pub(super) fn cases() -> Vec<Case> {
    vec![case!(
        notifications_popup::a_click_opens_the_list_and_the_close_chip_dismisses
    )]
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

/// The app on [`CONFIG`], once it has the name, with one notification listed and its popup open.
async fn opened(devices: &mut Devices) -> Outcome<(ConfigDir, RunningApp, Client, u32)> {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let client = Client::connect().await?;
    client.until_free().await?;
    let config = ConfigDir::create_painted(CONFIG, "")?;
    let app = RunningApp::start(&config)?;
    client.until_owned().await?;
    let id = client.notify(Note::new("listed").lasting(60_000)).await?;
    // The item gets the state on its own; a click before that opens an empty popup.
    tokio::time::sleep(Duration::from_secs(1)).await;
    devices.move_pointer(OUTPUT_WIDTH.saturating_sub(16), 20)?;
    devices.click()?;
    Ok((config, app, client, id))
}

async fn a_click_opens_the_list_and_the_close_chip_dismisses() -> Outcome {
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let (_config, app, mut client, id) = opened(&mut devices).await?;
    let (end, middle) = until_listed(&app).await?;
    let chip = u32::try_from(end.saturating_sub(16)).context("column")?;
    devices.move_pointer(chip, u32::try_from(middle).context("row")?)?;
    devices.click()?;
    ensure_eq("the close", &client.closed().await?, &(id, 2))?;
    app.stop_cleanly().await
}
