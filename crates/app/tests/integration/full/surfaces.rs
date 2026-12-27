//! `[surface.<name>]` on the sandbox's sway (#700): a centred surface and a corner one are where
//! the configuration says, and both slide off the output toward a side they do not touch.

use super::accepted;
use crate::app::RunningApp;
use crate::app::config::{ConfigDir, PROBE};
use crate::cases::{Case, case};
use crate::support::{Failure, Outcome, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::time::Duration;

const COLOUR: Rgb = [255, 0, 255];
const LOOK: Duration = Duration::from_millis(50);

/// The box `(left, top, right, bottom)`, inclusive, a surface paints.
type Bounds = (usize, usize, usize, usize);

/// A surface as a case writes it, and where it rests.
struct Placed {
    keys: &'static str,
    rest: Bounds,
    /// Whether a surface at `bounds` has left `rest` the way its `direction` says.
    moved: fn(Bounds, Bounds) -> bool,
}

/// A 600 by 300 box in the middle of the output, sliding out through the bottom.
const CENTRED: Placed = Placed {
    keys: "anchor = \"center\"\nwidth = 600\nheight = 300\n\
           [surface.main.animation]\nkind = \"slide\"\ndirection = \"bottom\"\n",
    rest: (340, 210, 939, 509),
    moved: |rest, now| now.1 > rest.1 && now.0 == rest.0 && now.2 == rest.2,
};

/// A 360 by 100 box 8 pixels in from the top right corner, sliding out through the left, which
/// it does not touch.
const CORNER: Placed = Placed {
    keys: "anchor = \"top_right\"\nwidth = 360\nheight = 100\n\
           margin = { top = 8, right = 8 }\n\
           [surface.main.animation]\nkind = \"slide\"\ndirection = \"left\"\n",
    rest: (912, 8, 1271, 107),
    moved: |rest, now| now.0 < rest.0 && now.1 == rest.1 && now.3 == rest.3,
};

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(surfaces::places_and_slides_a_centred_surface),
        case!(surfaces::places_and_slides_a_corner_surface),
    ]
}

async fn places_and_slides_a_centred_surface() -> Outcome {
    place_and_slide(&CENTRED).await
}

async fn places_and_slides_a_corner_surface() -> Outcome {
    place_and_slide(&CORNER).await
}

/// Shows `placed` where it says, hides it part of the way and all of it, and shows it again.
async fn place_and_slide(placed: &Placed) -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let config = ConfigDir::create(COLOUR, 30)?;
    let keys = placed.keys;
    config.rewrite(&format!(
        "[surface.main]\nmodule = \"{PROBE}\"\n{keys}duration_ms = 3000\neasing = \"linear\"\n"
    ))?;
    let app = RunningApp::start(&config)?;
    rests(&app, placed).await?;
    hides(&app, placed).await?;
    accepted(&app, &["surface", "show"]).await?;
    rests(&app, placed).await?;
    app.stop_cleanly().await
}

async fn rests(app: &RunningApp, placed: &Placed) -> Outcome {
    let rest = Some(placed.rest);
    until(app, "the surface to rest", move |bounds| bounds == rest).await
}

/// Hides the surface and watches it leave the way its `direction` says.
async fn hides(app: &RunningApp, placed: &Placed) -> Outcome {
    let (rest, moved) = (placed.rest, placed.moved);
    accepted(app, &["surface", "hide"]).await?;
    until(app, "the surface to slide", move |bounds| {
        bounds.is_some_and(|now| moved(rest, now))
    })
    .await?;
    until(app, "the surface to leave", |bounds| bounds.is_none()).await
}

/// Takes screenshots until the surface's bounds satisfy `wanted`.
async fn until(
    app: &RunningApp,
    what: &str,
    wanted: impl Fn(Option<Bounds>) -> bool + Send + Sync,
) -> Outcome {
    let mut last = None;
    let seen = within(what, watch(&wanted, &mut last)).await;
    seen.and_then(|found| found)
        .map_err(|failure| Failure::new(format!("{failure}\nlast: {last:?}\n{}", app.logged())))
}

/// Screenshots until `wanted`, leaving what the newest one showed in `last`.
async fn watch(
    wanted: &(impl Fn(Option<Bounds>) -> bool + Sync),
    last: &mut Option<Bounds>,
) -> Outcome {
    loop {
        *last = Screenshot::take().await?.bounds_of(COLOUR);
        if wanted(*last) {
            return Ok(());
        }
        tokio::time::sleep(LOOK).await;
    }
}
