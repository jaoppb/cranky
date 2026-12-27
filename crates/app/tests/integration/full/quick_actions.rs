//! The "Quick-actions panel" recipe on the real app, with built-ins only: a click on
//! `drawer_toggle` in the top bar opens the drawer, and the panel paints the sections that need no
//! service (the system card and the calendar). Its notification list marks what it shows as read
//! when the drawer opens, and not before.

use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::input::Devices;
use crate::notifications::client::{Client, Note};
use crate::support::{Context, Failure, Outcome, ensure, ensure_eq, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

/// `--accent` and `--surface-card` of the built-in palette.
const ACCENT: Rgb = [0xff, 0x5a, 0x1f];
const CARD: Rgb = [0x15, 0x15, 0x17];

const OUTPUT_WIDTH: u32 = 1280;
const OUTPUT_HEIGHT: u32 = 720;
const BAR_HEIGHT: u32 = 40;
/// The middle of the toggle, which is its cog: against the right end of the top bar, inside the
/// focus ring.
const TOGGLE: (u32, u32) = (OUTPUT_WIDTH - 17, BAR_HEIGHT / 2);
/// A point of the toggle's block beside its cog, filled only while the toggle is pressed.
const BESIDE_THE_COG: (usize, usize) = (1250, 8);
/// The panel's width, in `quick_actions.css`, and the drawer's right margin.
const PANEL_WIDTH: usize = 360;

const LOOK: Duration = Duration::from_millis(20);

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(quick_actions::toggle_opens_the_panel),
        case!(quick_actions::opening_the_drawer_marks_the_list_read),
    ]
}

async fn toggle_opens_the_panel() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let notifications = Client::connect().await?;
    notifications.until_free().await?;
    let config = ConfigDir::create_quick_actions(BAR_HEIGHT)?;
    let app = RunningApp::start(&config)?;
    within("the toggle to be painted", toggle_painted()).await??;
    devices.move_pointer(TOGGLE.0, TOGGLE.1)?;
    devices.click()?;
    let painted = within("the panel to be painted", panel_painted()).await;
    painted
        .and_then(|found| found)
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    // The default panel lists the notification section, which alone never claims the name.
    ensure_eq(
        "the owner of the name",
        &notifications.owner().await?,
        &None,
    )?;
    app.stop_cleanly().await
}

/// How many notifications `app` says were not seen; none while it does not answer.
async fn unread(app: &RunningApp) -> Outcome<Option<u64>> {
    let output = app.output(&["notifications", "list", "--json"]).await?;
    let state: Option<serde_json::Value> = serde_json::from_slice(&output.stdout).ok();
    Ok(state.and_then(|state| state.get("unread")?.as_u64()))
}

async fn until_unread(app: &RunningApp, wanted: u64) -> Outcome {
    within("the unread count", async {
        while unread(app).await? != Some(wanted) {
            tokio::time::sleep(LOOK).await;
        }
        Ok(())
    })
    .await
    .and_then(|reached| reached)
    .map_err(|failure: Failure| Failure::new(format!("{failure}\n{}", app.logged())))
}

/// Sends a notification and checks that it stays unseen while the drawer is hidden.
async fn unseen_behind_a_hidden_drawer(client: &Client, app: &RunningApp) -> Outcome {
    client.notify(Note::new("unseen").lasting(60_000)).await?;
    until_unread(app, 1).await?;
    // The hidden drawer has had its time to mark it, and must not have.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let hidden = unread(app).await?.context("unread")?;
    ensure_eq("unread with the drawer hidden", &hidden, &1)
}

/// The app on a drawer that lists notifications, once it has the name and its toggle is painted.
async fn listing_drawer(client: &Client) -> Outcome<(ConfigDir, RunningApp)> {
    client.until_free().await?;
    let config = ConfigDir::create_notifications_drawer(BAR_HEIGHT)?;
    let app = RunningApp::start(&config)?;
    client.until_owned().await?;
    within("the toggle to be painted", toggle_painted()).await??;
    Ok((config, app))
}

async fn opening_the_drawer_marks_the_list_read() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let client = Client::connect().await?;
    let (_config, app) = listing_drawer(&client).await?;
    unseen_behind_a_hidden_drawer(&client, &app).await?;
    devices.move_pointer(TOGGLE.0, TOGGLE.1)?;
    devices.click()?;
    until_unread(&app, 0).await?;
    app.stop_cleanly().await
}

/// Waits until the toggle's cog is on screen.
async fn toggle_painted() -> Outcome {
    let (x, y) = TOGGLE;
    let cog = (
        usize::try_from(x).map_err(|_| Failure::new("x"))?,
        usize::try_from(y).map_err(|_| Failure::new("y"))?,
    );
    loop {
        if Screenshot::take().await?.shows_at(cog, ACCENT)? {
            return Ok(());
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// The box of the system card, once it is on screen and the toggle is painted pressed: the
/// accent colour then fills the block around the cog.
fn card_beside_a_pressed_toggle(shot: &Screenshot) -> Option<(usize, usize)> {
    let (left, _, right, _) = shot.bounds_of(CARD)?;
    (shot.pixel(BESIDE_THE_COG.0, BESIDE_THE_COG.1)? == ACCENT).then_some((left, right))
}

/// Waits until the toggle is pressed and the panel is on screen with the system card, then checks
/// that the card fits the panel's width.
async fn panel_painted() -> Outcome {
    loop {
        let shot = Screenshot::take().await?;
        if let Some((left, right)) = card_beside_a_pressed_toggle(&shot) {
            return ensure(
                || right.saturating_sub(left) < PANEL_WIDTH,
                || format!("the system card spans {left}..{right}, wider than the panel"),
            );
        }
        tokio::time::sleep(LOOK).await;
    }
}
