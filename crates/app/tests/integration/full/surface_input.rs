//! The `input` of a surface, on the sandbox's sway: two blocks with a gap on a surface over
//! another one, and which of the two gets each click, in both `paint` modes.

use super::{OUTPUT_HEIGHT, OUTPUT_WIDTH, file_exists};
use crate::app::RunningApp;
use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::input::Devices;
use crate::support::{Context, Failure, Outcome, ensure, within};
use crate::wayland::sway::{self, Rgb, Screenshot};
use std::path::Path;
use std::time::Duration;

const BLOCKS: Rgb = [255, 0, 255];
const UNDER: Rgb = [0, 0, 255];
const LOOK: Duration = Duration::from_millis(50);

/// A point of each block, of the gap between them and of the room beside them.
const UPPER: (u32, u32) = (100, 30);
const LOWER: (u32, u32) = (100, 130);
const GAP: (u32, u32) = (100, 80);
const BESIDE: (u32, u32) = (300, 30);

/// Which surface a click reaches.
#[derive(Debug, Clone, Copy)]
enum Target {
    /// A block of the surface on top.
    Block,
    /// The surface under it.
    Under,
}

const DRAWN: [((u32, u32), Target); 4] = [
    (UPPER, Target::Block),
    (GAP, Target::Under),
    (LOWER, Target::Block),
    (BESIDE, Target::Under),
];

const NONE: [((u32, u32), Target); 4] = [
    (UPPER, Target::Under),
    (GAP, Target::Under),
    (LOWER, Target::Under),
    (BESIDE, Target::Under),
];

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(surface_input::drawn_takes_the_pointer_on_its_blocks_only),
        case!(surface_input::drawn_takes_the_pointer_on_its_blocks_only_on_subsurfaces),
        case!(surface_input::none_takes_no_click),
        case!(surface_input::none_takes_no_click_on_subsurfaces),
    ]
}

async fn drawn_takes_the_pointer_on_its_blocks_only() -> Outcome {
    clicks_reach("drawn", "composite", &DRAWN).await
}

async fn drawn_takes_the_pointer_on_its_blocks_only_on_subsurfaces() -> Outcome {
    clicks_reach("drawn", "subsurface", &DRAWN).await
}

async fn none_takes_no_click() -> Outcome {
    clicks_reach("none", "composite", &NONE).await
}

async fn none_takes_no_click_on_subsurfaces() -> Outcome {
    clicks_reach("none", "subsurface", &NONE).await
}

/// Starts two surfaces in the top left corner, the upper one taking `input` and painted as `paint`
/// says, and clicks each of `clicks`, which must reach its target and nothing else.
async fn clicks_reach(input: &str, paint: &str, clicks: &[((u32, u32), Target)]) -> Outcome {
    sway::set_scale(crate::wayland::bar::OUTPUT, 1).await?;
    let mut devices = Devices::connect(OUTPUT_WIDTH, OUTPUT_HEIGHT)?;
    let place = "anchor = \"top_left\"\nwidth = 400\nheight = 200\n";
    let toml = format!(
        "[surface.main]\nmodule = \"probe\"\n{place}layer = \"overlay\"\ninput = \"{input}\"\n\
         paint = \"{paint}\"\n\n[surface.under]\nmodule = \"under\"\n{place}"
    );
    let config = ConfigDir::create_stacked(&toml, BLOCKS, UNDER)?;
    let app = RunningApp::start(&config)?;
    painted(&app).await?;
    for &(point, target) in clicks {
        click(&mut devices, &config, (point, target))
            .await
            .map_err(|failure| {
                Failure::new(format!(
                    "{failure}\nat {point:?}, {target:?}\n{}",
                    app.logged()
                ))
            })?;
    }
    app.stop_cleanly().await
}

/// Waits until both surfaces are painted where the clicks go.
async fn painted(app: &RunningApp) -> Outcome {
    let shown = within("both surfaces to be painted", look()).await;
    shown
        .and_then(|found| found)
        .map_err(|failure| Failure::new(format!("{failure}\n{}", app.logged())))
}

async fn look() -> Outcome {
    let wanted = [
        (UPPER, BLOCKS),
        (LOWER, BLOCKS),
        (GAP, UNDER),
        (BESIDE, UNDER),
    ];
    loop {
        let screenshot = Screenshot::take().await?;
        if shows_all(&screenshot, &wanted)? {
            return Ok(());
        }
        tokio::time::sleep(LOOK).await;
    }
}

fn shows_all(screenshot: &Screenshot, wanted: &[((u32, u32), Rgb)]) -> Outcome<bool> {
    for &((x, y), colour) in wanted {
        let point = (
            usize::try_from(x).context("x")?,
            usize::try_from(y).context("y")?,
        );
        if !screenshot.shows_at(point, colour)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Clicks `point`, waits for the marker of `target` and fails if the other one was created too.
async fn click(
    devices: &mut Devices,
    config: &ConfigDir,
    ((x, y), target): ((u32, u32), Target),
) -> Outcome {
    let (block, under) = (config.block_marker(), config.under_marker());
    let (reached, missed) = match target {
        Target::Block => (&block, &under),
        Target::Under => (&under, &block),
    };
    devices.move_pointer(x, y)?;
    devices.click()?;
    within("the click to arrive", file_exists(reached)).await?;
    ensure(
        || !missed.exists(),
        || "the click reached both surfaces".to_string(),
    )?;
    remove(reached)
}

fn remove(marker: &Path) -> Outcome {
    std::fs::remove_file(marker).context("remove a marker")
}
