//! The "Quick-actions panel" recipe on the real app, with built-ins only: a click on
//! `drawer_toggle` in the top bar opens the drawer, and the panel paints the sections that need no
//! service (the system card and the calendar).

use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::input::Devices;
use crate::support::{Failure, Outcome, ensure, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

/// `--accent`, `--fg` and `--surface-card` of the built-in palette.
const ACCENT: Rgb = [0xff, 0x5a, 0x1f];
const TEXT: Rgb = [0xe6, 0xe3, 0xdc];
const CARD: Rgb = [0x15, 0x15, 0x17];

const OUTPUT_WIDTH: u32 = 1280;
const OUTPUT_HEIGHT: u32 = 720;
const BAR_HEIGHT: u32 = 40;
/// Where the toggle sits: against the right end of the top bar, past the bar's padding.
const TOGGLE: (u32, u32) = (OUTPUT_WIDTH - 22, BAR_HEIGHT / 2);
/// The panel's width, in `quick_actions.css`, and the drawer's right margin.
const PANEL_WIDTH: usize = 360;

const LOOK: Duration = Duration::from_millis(20);

pub(super) fn cases() -> Vec<Case> {
    vec![case!(quick_actions::toggle_opens_the_panel)]
}

async fn toggle_opens_the_panel() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let config = ConfigDir::create_quick_actions(BAR_HEIGHT)?;
    let app = RunningApp::start(&config)?;
    within("the toggle to be painted", toggle_painted()).await??;
    devices.move_pointer(TOGGLE.0, TOGGLE.1)?;
    devices.click()?;
    let painted = within("the panel to be painted", panel_painted()).await;
    painted
        .and_then(|found| found)
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    app.stop_cleanly().await
}

/// Waits until the toggle's icon, the only text of the top bar, is on screen.
async fn toggle_painted() -> Outcome {
    let bar = usize::try_from(BAR_HEIGHT).map_err(|_| Failure::new("height"))?;
    loop {
        let shot = Screenshot::take().await?;
        if shot.bounds_of(TEXT).is_some_and(|(_, top, _, _)| top < bar) {
            return Ok(());
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// The box of the system card, once it is on screen and the toggle is painted pressed: the
/// accent colour then reaches from the top bar down into the panel.
fn card_beside_a_pressed_toggle(shot: &Screenshot, bar: usize) -> Option<(usize, usize)> {
    let (left, _, right, _) = shot.bounds_of(CARD)?;
    let (_, top, _, bottom) = shot.bounds_of(ACCENT)?;
    (top < bar && bottom > bar).then_some((left, right))
}

/// Waits until the toggle is pressed and the panel is on screen with the system card, then checks
/// that the card fits the panel's width.
async fn panel_painted() -> Outcome {
    let bar = usize::try_from(BAR_HEIGHT).map_err(|_| Failure::new("height"))?;
    loop {
        let shot = Screenshot::take().await?;
        if let Some((left, right)) = card_beside_a_pressed_toggle(&shot, bar) {
            return ensure(
                || right.saturating_sub(left) < PANEL_WIDTH,
                || format!("the system card spans {left}..{right}, wider than the panel"),
            );
        }
        tokio::time::sleep(LOOK).await;
    }
}
