//! Showing and hiding a bar with no animation around the compositor's configures (#657): a bar
//! that starts hidden, and a hide that reaches the bar before the answer to a show.

use super::{PROBE, PROBE_HEIGHT, accepted, hidden_by, shown_by, started};
use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::sandbox::pause::PausedSway;
use crate::support::{Outcome, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

/// The colour of the hidden bar's panel.
const PANEL: Rgb = [0, 255, 255];

/// How many times a show is overtaken by a hide.
const ROUNDS: u32 = 50;

/// How long the bar gets to act on what it was told, where nothing on screen says that it did: a
/// stopped sway draws nothing, and a hidden bar looks the same before and after.
const ACT: Duration = Duration::from_millis(50);

/// How long a wait sleeps between two looks.
const LOOK: Duration = Duration::from_millis(20);

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(show_hide::shows_a_bar_that_started_hidden),
        case!(show_hide::survives_a_hide_that_overtakes_a_show),
    ]
}

/// A second bar with `visible = false`, no animation and no backdrop is shown by command.
async fn shows_a_bar_that_started_hidden() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let config = ConfigDir::create_with_drawer((PROBE, PROBE_HEIGHT), PANEL, &[])?;
    let mut app = RunningApp::start(&config)?;
    // Both bars are committed together: once the top one is painted, the hidden one has had its
    // configure.
    app.until_bar_shows(PROBE, super::probe_height()?).await?;
    tokio::time::sleep(ACT).await;
    accepted(&app, &["bar", "show", "drawer"]).await?;
    let painted = within("the hidden bar to show", panel_painted()).await;
    painted
        .and_then(|found| found)
        .map_err(|failure| crate::support::Failure::new(format!("{failure}\n{}", app.logged())))?;
    app.stop_cleanly().await
}

async fn panel_painted() -> Outcome {
    while Screenshot::take().await?.bounds_of(PANEL).is_none() {
        tokio::time::sleep(LOOK).await;
    }
    Ok(())
}

/// With sway stopped, the bar takes a show and then a hide before the configure of the show can
/// arrive. It keeps running, stays hidden and can still be shown.
async fn survives_a_hide_that_overtakes_a_show() -> Outcome {
    let (_devices, _config, mut app) = started().await?;
    hidden_by(&mut app, &["bar", "hide"]).await?;
    for _ in 0..ROUNDS {
        overtake_a_show(&app).await?;
        app.until_bar_is_gone(PROBE, super::probe_height()?).await?;
    }
    shown_by(&mut app, &["bar", "show"]).await?;
    app.stop_cleanly().await
}

/// Shows and hides the bar while sway is stopped, then lets sway answer.
async fn overtake_a_show(app: &RunningApp) -> Outcome {
    let paused = PausedSway::pause()?;
    for command in ["show", "hide"] {
        accepted(app, &["bar", command]).await?;
        tokio::time::sleep(ACT).await;
    }
    drop(paused);
    tokio::time::sleep(ACT).await;
    Ok(())
}
