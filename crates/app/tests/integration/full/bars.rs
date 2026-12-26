//! A left bar holding every built-in module, so the vertical layouts are covered together: the
//! real app paints the built-in `bar` module with the modules of `assets/modules` in a narrow
//! column. The workspace module renders empty (the sandbox has no Hyprland), and so do the
//! systray and the mpris module (no tray item, no player).

use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::support::{Failure, Outcome, ensure, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

/// The colours of the built-in style sheets: the bar's background, the clock's text and the
/// label plate of a metrics reading.
const BAR: Rgb = [0x0c, 0x0c, 0x0d];
const CLOCK_TEXT: Rgb = [0xe6, 0xe3, 0xdc];
const METRICS_PLATE: Rgb = [0x2a, 0x2a, 0x2f];

/// The width of the left bar.
const THICKNESS: u32 = 100;

/// How long a wait sleeps between two looks.
const LOOK: Duration = Duration::from_millis(20);

pub(super) fn cases() -> Vec<Case> {
    vec![case!(bars::paints_every_module_inside_a_left_bar)]
}

/// The bar is painted on the left edge, and the clock and the metrics paint inside it and never past it.
async fn paints_every_module_inside_a_left_bar() -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let config = ConfigDir::create_left_bar_of_every_module(THICKNESS)?;
    let app = RunningApp::start(&config)?;
    let found = within("the modules to be painted", modules_painted())
        .await
        .and_then(|found| found)
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))?;
    ensure_inside_the_column(found)?;
    app.stop_cleanly().await
}

/// Waits until the bar, the clock's text and a metrics plate are on screen, and returns their boxes.
async fn modules_painted() -> Outcome<[(usize, usize, usize, usize); 3]> {
    loop {
        let screenshot = Screenshot::take().await?;
        if let (Some(bar), Some(clock), Some(metrics)) = (
            screenshot.bounds_of(BAR),
            screenshot.bounds_of(CLOCK_TEXT),
            screenshot.bounds_of(METRICS_PLATE),
        ) {
            return Ok([bar, clock, metrics]);
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// Fails unless the bar and the modules are inside the bar's width.
fn ensure_inside_the_column(boxes: [(usize, usize, usize, usize); 3]) -> Outcome {
    let width = usize::try_from(THICKNESS).map_err(|_| Failure::new("a width beyond usize"))?;
    for (name, bounds) in ["the bar", "the clock", "the metrics"]
        .into_iter()
        .zip(boxes)
    {
        let (_, _, right, _) = bounds;
        ensure(
            || right < width,
            || format!("{name} reaches x {right}, past the {width} wide bar"),
        )?;
    }
    Ok(())
}
