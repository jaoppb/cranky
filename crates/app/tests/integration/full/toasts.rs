//! The built-in `notification_toasts` on the sandbox's sway: a `Notify` of an app maps the toast
//! surface over another one, a click reaches a toast or what is under the gap, a burst grows and
//! shrinks the stack, and do not disturb holds a toast back.

use super::{OUTPUT_HEIGHT, OUTPUT_WIDTH, file_exists};
use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::input::Devices;
use crate::notifications::client::{Client, Note};
use crate::notifications::command_line::{prints, serving};
use crate::support::{Context, Failure, Outcome, ensure, ensure_eq, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

/// The band of a toast of normal urgency, `--fg` of `base.css`.
const BAND: Rgb = [0xe6, 0xe3, 0xdc];
/// The band of a critical toast, `--danger` of `base.css`.
const CRITICAL_BAND: Rgb = [0xff, 0x4d, 0x6a];
const UNDER: Rgb = [0, 0, 255];
const LOOK: Duration = Duration::from_millis(50);

/// The column of the output that crosses the right end of each band, where no text is.
const COLUMN: usize = 1274;

/// How far down the stack can reach on the output of the sandbox.
const ROWS: usize = 720;

/// The rows from the top of the output that what is under covers.
const UNDER_ROWS: usize = 700;

/// The first row below the height an `auto` surface has before anything is measured: the top
/// margin of [`CONFIG`], then 30 rows.
const FIRST_FRAME_END: usize = 40;

/// Longer than any case runs.
const LASTING: i32 = 60_000;

const CONFIG: &str = r#"[notifications]
enabled = true

[surface.under]
module = "under"
anchor = "top_right"
width = 400
height = 700

[surface.toasts]
module = "notification_toasts"
anchor = "top_right"
width = 360
height = "auto"
margin = { top = 10, right = 0, bottom = 0, left = 0 }
layer = "overlay"
input = "drawn"
visible = false
"#;

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(toasts::a_notification_maps_the_surface_and_running_out_unmaps_it),
        case!(toasts::a_click_dismisses_a_toast_and_passes_through_the_gap),
        case!(toasts::a_click_runs_the_default_action_of_a_toast),
        case!(toasts::a_click_on_a_button_runs_its_action),
        case!(toasts::a_burst_grows_and_shrinks_the_stack),
        case!(toasts::a_stack_ends_at_the_size_of_the_toasts_it_holds),
        case!(toasts::do_not_disturb_hides_the_next_toast),
    ]
}

/// The app on [`CONFIG`] with `client`, once it has the name and painted what is under.
async fn started() -> Outcome<(ConfigDir, RunningApp, Client)> {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let client = Client::connect().await?;
    client.until_free().await?;
    let config = ConfigDir::create_stacked(CONFIG, UNDER, UNDER)?;
    let app = RunningApp::start(&config)?;
    client.until_owned().await?;
    until("what is under to be painted", |shot| {
        shot.pixel(COLUMN, 100) == Some(UNDER)
    })
    .await
    .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    Ok((config, app, client))
}

/// Waits for a screenshot that is as `wanted`.
async fn until(
    what: &str,
    wanted: impl Fn(&Screenshot) -> bool + Send + Sync,
) -> Outcome<Screenshot> {
    within(what, screenshot_that(wanted)).await?
}

async fn screenshot_that(
    wanted: impl Fn(&Screenshot) -> bool + Send + Sync,
) -> Outcome<Screenshot> {
    let mut shot = Screenshot::take().await?;
    while !wanted(&shot) {
        tokio::time::sleep(LOOK).await;
        shot = Screenshot::take().await?;
    }
    Ok(shot)
}

/// The first and last row of each band of the stack, top to bottom.
fn bands(shot: &Screenshot) -> Vec<(usize, usize)> {
    let mut bands: Vec<(usize, usize)> = Vec::new();
    for row in (0..ROWS).filter(|&row| shot.pixel(COLUMN, row) == Some(BAND)) {
        match bands.last_mut() {
            Some((_, last)) if last.saturating_add(1) == row => *last = row,
            _ => bands.push((row, row)),
        }
    }
    bands
}

/// Waits for `count` toasts to be on screen.
async fn until_bands(app: &RunningApp, count: usize) -> Outcome<Screenshot> {
    until("the toasts", |shot| bands(shot).len() == count)
        .await
        .map_err(|failure| {
            Failure::new(format!(
                "{failure}: wanted {count} toasts\n{}",
                app.logged()
            ))
        })
}

/// The last row where something is over what is under.
fn bottom_edge(shot: &Screenshot) -> Option<usize> {
    (0..UNDER_ROWS).rfind(|&row| shot.pixel(COLUMN, row) != Some(UNDER))
}

/// Waits for a stack of `count` toasts that grew while shown to reach its full height, which a
/// case does before it clicks: it ends on the same row in two screenshots in a row. Before that, a
/// spot of a toast can still be what is under, which then takes the click. A stack that is mapped
/// with its toast needs none of this: it maps at the height that was measured.
async fn until_settled(app: &RunningApp, count: usize) -> Outcome<Screenshot> {
    within("the toasts to settle", settled(count))
        .await
        .and_then(|found| found)
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))
}

async fn settled(count: usize) -> Outcome<Screenshot> {
    let mut before = None;
    loop {
        let shot = screenshot_that(|shot| bands(shot).len() == count).await?;
        let edge = bottom_edge(&shot).filter(|&row| row >= FIRST_FRAME_END);
        if edge.is_some() && edge == before {
            return Ok(shot);
        }
        before = edge;
        tokio::time::sleep(LOOK).await;
    }
}

async fn a_notification_maps_the_surface_and_running_out_unmaps_it() -> Outcome {
    let (_config, app, client) = started().await?;
    client.notify(Note::new("short").lasting(1500)).await?;
    until_bands(&app, 1).await?;
    until_bands(&app, 0).await?;
    until("what is under to show again", |shot| {
        shot.pixel(COLUMN, 30) == Some(UNDER)
    })
    .await?;
    app.stop_cleanly().await
}

/// The rows of the clear gap under the first toast: what is under, between the two bands.
fn gap(shot: &Screenshot) -> Option<usize> {
    let [(_, first), (second, _)] = bands(shot)[..] else {
        return None;
    };
    let clear: Vec<usize> = (first..second)
        .filter(|&row| shot.pixel(COLUMN, row) == Some(UNDER))
        .collect();
    clear.get(clear.len().checked_div(2)?).copied()
}

/// Clicks the column left of the middle of the stack at `row`.
fn click(devices: &mut Devices, row: usize) -> Outcome {
    click_at(devices, (1100, row))
}

fn click_at(devices: &mut Devices, (column, row): (u32, usize)) -> Outcome {
    devices.move_pointer(column, u32::try_from(row).context("row")?)?;
    devices.click()
}

async fn a_click_dismisses_a_toast_and_passes_through_the_gap() -> Outcome {
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let (config, app, mut client) = started().await?;
    let older = two_toasts(&client).await?;
    let shot = until_settled(&app, 2).await?;
    click_the_gap(&mut devices, &config, &shot).await?;
    let (second, _) = *bands(&shot).get(1).context("the second toast")?;
    click(&mut devices, second.saturating_add(4))?;
    // The newer is on top, so the second is the older; a dismissal closes with reason 2.
    ensure_eq("the close", &client.closed().await?, &(older, 2))?;
    until_bands(&app, 1).await?;
    app.stop_cleanly().await
}

/// Sends two notifications that stay and returns the number of the older one.
async fn two_toasts(client: &Client) -> Outcome<u32> {
    let older = client.notify(Note::new("older").lasting(LASTING)).await?;
    client.notify(Note::new("newer").lasting(LASTING)).await?;
    Ok(older)
}

async fn click_the_gap(devices: &mut Devices, config: &ConfigDir, shot: &Screenshot) -> Outcome {
    click(devices, gap(shot).context("a gap between two toasts")?)?;
    within(
        "the click to reach what is under",
        file_exists(&config.under_marker()),
    )
    .await
}

async fn a_click_runs_the_default_action_of_a_toast() -> Outcome {
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let (_config, app, mut client) = started().await?;
    let note = Note::new("open me").offering(&["default"]);
    let id = client.notify(note.lasting(LASTING)).await?;
    let shot = until_bands(&app, 1).await?;
    let (top, _) = *bands(&shot).first().context("the toast")?;
    click(&mut devices, top.saturating_add(4))?;
    let (told, key, token) = client.invoked_with_token().await?;
    ensure_eq("the action", &(told, key), &(id, "default".to_owned()))?;
    ensure(|| !token.is_empty(), || "an empty token".to_owned())?;
    ensure_eq("the close", &client.closed().await?, &(id, 2))?;
    until_bands(&app, 0).await?;
    app.stop_cleanly().await
}

/// The column of the second of two buttons, and its row under the top of the band: past the band,
/// the padding and the text.
const SECOND_BUTTON: (u32, usize) = (1180, 72);

async fn a_click_on_a_button_runs_its_action() -> Outcome {
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let (_config, app, mut client) = started().await?;
    let note = Note::new("answer me").offering(&["default", "reply", "read"]);
    let id = client.notify(note.lasting(LASTING)).await?;
    let shot = until_bands(&app, 1).await?;
    let (top, _) = *bands(&shot).first().context("the toast")?;
    click_at(
        &mut devices,
        (SECOND_BUTTON.0, top.saturating_add(SECOND_BUTTON.1)),
    )?;
    ensure_eq(
        "the action",
        &client.invoked().await?,
        &(id, "read".to_owned()),
    )?;
    ensure_eq("the close", &client.closed().await?, &(id, 2))?;
    until_bands(&app, 0).await?;
    app.stop_cleanly().await
}

/// Sends ten notifications that stay.
async fn burst(client: &Client) -> Outcome<Vec<u32>> {
    let mut ids = Vec::new();
    for index in 0..10 {
        let summary = format!("burst {index}");
        ids.push(client.notify(Note::new(&summary).lasting(LASTING)).await?);
    }
    Ok(ids)
}

/// Closes `ids` one at a time, newest first, and follows the stack down to nothing.
async fn drain(app: &RunningApp, client: &Client, ids: &[u32]) -> Outcome {
    for (left, id) in ids.iter().enumerate().rev() {
        client.close(*id).await.context("close")?;
        until_bands(app, left.min(5)).await?;
    }
    Ok(())
}

async fn a_burst_grows_and_shrinks_the_stack() -> Outcome {
    let (_config, app, client) = started().await?;
    let ids = burst(&client).await?;
    until_bands(&app, 5).await?;
    drain(&app, &client, &ids).await?;
    closed_at_once(&client).await?;
    until_bands(&app, 1).await?;
    app.stop_cleanly().await
}

/// Waits for `count` toasts whose stack ends on `edge`, the row its size puts it on.
async fn until_ends_on(app: &RunningApp, count: usize, edge: Option<usize>) -> Outcome {
    let sized = |shot: &Screenshot| bands(shot).len() == count && bottom_edge(shot) == edge;
    until("the stack at its size", sized)
        .await
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    Ok(())
}

async fn a_stack_ends_at_the_size_of_the_toasts_it_holds() -> Outcome {
    let (_config, app, client) = started().await?;
    client.notify(Note::new("first").lasting(LASTING)).await?;
    let one = bottom_edge(&until_bands(&app, 1).await?);
    let id = joins_below(&app, &client, one).await?;
    client.close(id).await.context("close")?;
    until_ends_on(&app, 1, one).await?;
    app.stop_cleanly().await
}

/// Sends a second toast, waits for the stack to end below `one`, and returns its number.
async fn joins_below(app: &RunningApp, client: &Client, one: Option<usize>) -> Outcome<u32> {
    let id = client.notify(Note::new("second").lasting(LASTING)).await?;
    let two = bottom_edge(&until_settled(app, 2).await?);
    ensure(|| two > one, || "the stack did not grow".to_string())?;
    Ok(id)
}

/// Sends one that is closed as soon as it has arrived, then one that stays: the app must still be
/// there to show it.
async fn closed_at_once(client: &Client) -> Outcome {
    let id = client.notify(Note::new("gone").lasting(LASTING)).await?;
    client.close(id).await.context("close")?;
    client.notify(Note::new("after").lasting(LASTING)).await?;
    Ok(())
}

/// [`started`], with do not disturb turned on.
async fn undisturbed() -> Outcome<(ConfigDir, RunningApp, Client)> {
    let (config, app, client) = started().await?;
    serving(&app).await?;
    prints(&app, &["dnd", "on"], "on\n").await?;
    Ok((config, app, client))
}

/// Sends one of normal urgency, then a critical one, and returns the number of the latter.
async fn held_then_critical(client: &Client) -> Outcome<u32> {
    client.notify(Note::new("held").lasting(LASTING)).await?;
    client
        .notify(Note::new("urgent").hinted("urgency", 2_u8))
        .await
}

/// The critical notification is sent after the normal one, so a screen that shows its toast was
/// drawn with both at hand; closing it then unmaps the surface unless the other has a toast too.
async fn do_not_disturb_hides_the_next_toast() -> Outcome {
    let (_config, app, client) = undisturbed().await?;
    let critical = held_then_critical(&client).await?;
    only_the_critical_toast(&app).await?;
    client.close(critical).await.context("close")?;
    until_nothing_covers(&app).await?;
    app.stop_cleanly().await
}

/// Waits for the toast of a critical notification, and fails if one of normal urgency is with it.
async fn only_the_critical_toast(app: &RunningApp) -> Outcome {
    let shown = |shot: &Screenshot| shot.pixel(COLUMN, 30) == Some(CRITICAL_BAND);
    let shot = until("the critical toast", shown)
        .await
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    ensure_eq("the toasts of normal urgency", &bands(&shot), &Vec::new())
}

/// Waits for what is under to show where the top of the stack was.
async fn until_nothing_covers(app: &RunningApp) -> Outcome {
    until("the surface to unmap", |shot| {
        shot.pixel(COLUMN, 30) == Some(UNDER)
    })
    .await
    .map(|_| ())
    .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))
}
