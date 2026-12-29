//! The Wayland adapter (`src/adapters/wayland/adapters/wayland/`) against a
//! headless sway: connect, bind, configure, submit, and the wait on the
//! display socket that #30 rewrites.

pub mod bar;
pub mod sway;

use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq};
use bar::{Bar, Frame};
use cranky_config::domain::MonitorPatterns;
use cranky_config::domain::{BarConfig, BarName, BarSize, BarsConfig, Config, Edge};
use cranky_events::core::{InteractionEvent, SurfaceLifecycleEvent};
use cranky_primitives::geometry::{Scale, Size};
use cranky_primitives::{ModuleId, MonitorId};
use sway::Rgb;

const RED: Rgb = [255, 0, 0];
const GREEN: Rgb = [0, 255, 0];
const BLUE: Rgb = [0, 0, 255];

/// Rounds of the socket-wait case: each needs a fresh read of the socket.
const ROUNDS: u8 = 50;

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(wayland::binds_the_output),
        case!(wayland::reserves_its_exclusive_zone_once_configured),
        case!(wayland::reserves_its_width_on_a_left_edge),
        case!(wayland::shows_each_submitted_buffer),
        case!(wayland::runs_two_bars_on_one_output),
        case!(wayland::follows_an_output_plugged_in_and_out),
        case!(wayland::keeps_reading_the_socket_across_many_wakes),
        case!(wayland::tells_the_logical_size_of_a_scaled_and_rotated_output),
    ]
}

async fn binds_the_output() -> Outcome {
    // The sway is shared, and a case that failed half-way may have left it
    // at another scale.
    sway::set_scale(bar::OUTPUT, 1).await?;
    let mut bar = Bar::connect()?;
    bar.drive_until("the output to be announced", |bar| bar.scale().is_some())
        .await?;
    ensure_eq("output scale", &bar.scale(), &Some(Scale::new(1.0)))
}

async fn reserves_its_exclusive_zone_once_configured() -> Outcome {
    let mut bar = Bar::connect()?;
    bar.until_configured().await?;
    ensure(
        || bar.renders_requested() > 0,
        || "the configure did not ask for a render".to_string(),
    )?;
    // sway maps a layer surface, and honours its zone, on its first buffer.
    bar.paint(RED)?;
    bar.until_on_screen(RED).await?;
    ensure_eq(
        "top of the workspace below the bar",
        &sway::workspace_top().await?,
        &i64::from(Bar::height()),
    )
}

/// A bar on the left edge is sized by its width, and its zone takes room from
/// the left of the workspace, not from the top.
async fn reserves_its_width_on_a_left_edge() -> Outcome {
    const THICKNESS: u32 = 48;
    let side = BarConfig::named(BarName::main())
        .with_edge(Edge::Left)
        .with_size(BarSize::Pixels(THICKNESS));
    let config = Config::default().with_bars(BarsConfig::new(vec![side]));
    let mut bar = Bar::connect_with(config)?;
    bar.until_configured().await?;
    bar.paint_sized(RED, Size::new(THICKNESS, bar::OUTPUT_HEIGHT))?;
    bar.until_side_bar_on_screen(RED, usize::try_from(THICKNESS).context("thickness")?)
        .await?;
    ensure_eq(
        "left of the workspace beside the bar",
        &sway::workspace_left().await?,
        &i64::from(THICKNESS),
    )?;
    ensure_eq("top of the workspace", &sway::workspace_top().await?, &0)
}

/// Each buffer replaces the one before it, edge to edge and no further.
async fn shows_each_submitted_buffer() -> Outcome {
    let mut bar = Bar::connect()?;
    bar.until_configured().await?;
    for colour in [RED, GREEN, BLUE] {
        bar.paint(colour)?;
        bar.until_on_screen(colour).await?;
    }
    Ok(())
}

/// The regression #30 risks: a wait that reports the socket readable once
/// and never again. Every round needs a fresh read of the socket (sway
/// announces a new output scale), with buffers submitted in between as the
/// app would. The last buffer has a colour of its own, so seeing it on screen
/// shows the loop still takes a wake that comes with no socket traffic.
async fn keeps_reading_the_socket_across_many_wakes() -> Outcome {
    let mut bar = Bar::connect()?;
    bar.until_configured().await?;
    for round in 1..=ROUNDS {
        // Ends on scale 1, so the last screenshot is in output pixels.
        let scale: u8 = if round % 2 == 0 { 1 } else { 2 };
        let colour = if round % 2 == 0 { GREEN } else { RED };
        sway::set_scale(bar::OUTPUT, scale).await?;
        let expected = Some(Scale::new(f32::from(scale)));
        bar.drive_until("the new output scale to arrive", |bar| {
            bar.scale() == expected
        })
        .await?;
        bar.paint(colour)?;
    }
    ensure(
        || bar.renders_requested() > 1,
        || "the scale changes never reconfigured the bar".to_string(),
    )?;
    bar.paint(BLUE)?;
    bar.until_on_screen(BLUE).await
}

/// The size scripts get is the logical one: the mode turned as the output is and divided by its
/// scale, a fraction included.
async fn tells_the_logical_size_of_a_scaled_and_rotated_output() -> Outcome {
    let mut bar = Bar::connect()?;
    bar.until_configured().await?;
    let outcome = sizes_while_scaled_and_rotated(&mut bar).await;
    // The sway is shared: the next case must find the output as it was.
    sway::set_transform(bar::OUTPUT, "normal").await?;
    sway::set_scale(bar::OUTPUT, 1).await?;
    outcome
}

async fn sizes_while_scaled_and_rotated(bar: &mut Bar) -> Outcome {
    let steps = [
        ("normal", "2", Size::new(640, 360)),
        ("90", "2", Size::new(360, 640)),
        ("270", "1", Size::new(720, 1280)),
        ("180", "1.5", Size::new(853, 480)),
    ];
    for (transform, scale, expected) in steps {
        sway::set_transform(bar::OUTPUT, transform).await?;
        sway::set_scale(bar::OUTPUT, scale).await?;
        let what = format!("{expected:?} at transform {transform} and scale {scale}");
        bar.drive_until(&what, |bar| bar.size() == Some(expected))
            .await?;
    }
    Ok(())
}

/// The bars of `runs_two_bars_on_one_output`: `main` on top, `side` on the left, opened second.
fn top_and_left(top_thickness: u32, side_thickness: u32) -> Outcome<Config> {
    let side = BarName::new("side").context("bar name")?;
    let top = BarConfig::named(BarName::main()).with_size(BarSize::Pixels(top_thickness));
    let left = BarConfig::named(side)
        .with_edge(Edge::Left)
        .with_size(BarSize::Pixels(side_thickness))
        .with_order(1);
    Ok(Config::default().with_bars(BarsConfig::new(vec![top, left])))
}

/// Paints the root of `main` red along the top and the root of `side` green down the left.
fn paint_roots(bar: &Bar, top_thickness: u32, side_thickness: u32) -> Outcome {
    let main_root = Frame::root(BarName::main(), ModuleId::new(1));
    let side_root = Frame::root(BarName::new("side").context("bar name")?, ModuleId::new(2));
    let top = Size::new(bar::OUTPUT_WIDTH, top_thickness);
    bar.paint_frame(&main_root, (RED, top))?;
    bar.paint_frame(
        &side_root,
        (GREEN, Size::new(side_thickness, bar::OUTPUT_HEIGHT)),
    )
}

/// A top bar and a left bar share the output: each shows its own root, and their zones meet at
/// the corner, the first by `order` reserving its room first.
async fn runs_two_bars_on_one_output() -> Outcome {
    const TOP: u32 = 30;
    const SIDE: u32 = 48;
    let mut bar = Bar::connect_with(top_and_left(TOP, SIDE)?)?;
    bar.drive_until("both bars to be configured", |bar| {
        bar.renders_requested() >= 2
    })
    .await?;
    paint_roots(&bar, TOP, SIDE)?;
    // Beyond the side bar on the top row, and below the top bar on the left column.
    let beyond_side = usize::try_from(SIDE).context("side")?.saturating_add(100);
    bar.until_probes_on_screen(&[((beyond_side, 5), RED), ((5, 400), GREEN)])
        .await?;
    ensure_eq(
        "top of the workspace",
        &sway::workspace_top().await?,
        &i64::from(TOP),
    )?;
    ensure_eq(
        "left of the workspace",
        &sway::workspace_left().await?,
        &i64::from(SIDE),
    )
}

/// A bar that accepts every output and one that accepts only a later one: the later output gets
/// both once it is plugged in, and loses both once it is unplugged, with the first output's bar
/// untouched. A popup open on the unplugged output closes, and its owner is told.
async fn follows_an_output_plugged_in_and_out() -> Outcome {
    let everywhere = BarConfig::named(BarName::main());
    let second = BarName::new("second").context("bar name")?;
    let patterns = MonitorPatterns::new(vec!["!HEADLESS-1".to_string()]);
    let only_later = BarConfig::named(second)
        .with_monitors(patterns)
        .with_order(1);
    let config = Config::default().with_bars(BarsConfig::new(vec![everywhere, only_later]));
    let mut bar = Bar::connect_with(config)?;
    bar.until_configured().await?;
    let configured_before = bar.renders_requested();

    let plugged = sway::create_output().await?;
    let outcome = plugged_output_lifecycle(&mut bar, &plugged, configured_before).await;
    if outcome.is_err() {
        // The sway is shared: the next case must not find the extra output.
        let _ = sway::unplug(&plugged).await;
    }
    outcome
}

/// What a bar does while `plugged` comes and goes.
async fn plugged_output_lifecycle(
    bar: &mut Bar,
    plugged: &str,
    configured_before: usize,
) -> Outcome {
    bar.drive_until("the plugged output to get its bars", |bar| {
        bar.scale_on(plugged).is_some()
            && bar.renders_requested() >= configured_before.saturating_add(2)
    })
    .await?;
    unplug_tells_the_popup_owner(bar, plugged).await?;
    ensure(
        || bar.scale().is_some(),
        || "the first output lost its bar with the other one".to_string(),
    )
}

/// Paints the root of the bar on `output` at that output's width: a surface maps with a frame of
/// its own size only.
fn paint_root_on(bar: &Bar, output: &str) -> Outcome {
    let width = bar.size_on(output).context("the output's size")?.width();
    let root = Frame::root_on(BarName::main(), ModuleId::new(1), output);
    bar.paint_frame(&root, (RED, Size::new(width, Bar::height())))
}

/// Unplugs `plugged` with a popup open on it: its bars go, and the module that owns the popup is
/// told it closed.
async fn unplug_tells_the_popup_owner(bar: &mut Bar, plugged: &str) -> Outcome {
    // A module's popup is open on the output that goes away, over a bar sway has mapped.
    let owner = ModuleId::new(7);
    paint_root_on(bar, plugged)?;
    bar.settle().await?;
    bar.open_popup(owner, plugged)?;
    // Let the popup be configured while its bar still exists.
    bar.settle().await?;
    let mut messages = bar.tap();
    sway::unplug(plugged).await?;
    bar.drive_until("the unplugged output to lose its bars", |bar| {
        bar.scale_on(plugged).is_none()
    })
    .await?;
    ensure_eq(
        "what the owner of the popup was told",
        &std::iter::from_fn(|| messages.try_recv().ok()).collect::<Vec<_>>(),
        &vec![(
            owner,
            MonitorId::new(plugged),
            InteractionEvent::Lifecycle(SurfaceLifecycleEvent::PopupDismissed),
        )],
    )?;
    Ok(())
}
