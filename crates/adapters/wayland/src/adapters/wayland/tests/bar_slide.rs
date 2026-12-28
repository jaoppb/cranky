//! Sliding bars: what the layer surface is asked when a bar slides out and in, on a horizontal and
//! on a vertical edge, when a slide turns around, and when no frame callback ever arrives.

use crate::adapters::wayland::bar_geometry::BarGeometry;
use crate::adapters::wayland::bar_slide::SlideClock;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::tests::fixture::Fake;
use crate::adapters::wayland::tests::fixture::wire::{Request, SET_INPUT_REGION, id};
use crate::adapters::wayland::types::ConfigureGate;
use cranky_config::domain::{
    Anchor, BarConfig, BarName, BarSize, BarsConfig, Config, Edge, Exclusivity, Extent, Extents,
    Paint, Placement, RenderingMode, Visibility,
};
use cranky_events::signals::{BarSite, BarState, BarStatesMap};
use cranky_primitives::geometry::Size;
use cranky_primitives::{DynamicValue, ModuleOptions, MonitorId};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// `wl_surface.{attach,commit,frame}`.
pub(super) const ATTACH: u16 = 1;
pub(super) const FRAME: u16 = 3;
pub(super) const COMMIT: u16 = 6;
/// `zwlr_layer_surface_v1.{set_exclusive_zone,set_margin}`.
const SET_ZONE: u16 = 2;
pub(super) const SET_MARGIN: u16 = 3;

const THICKNESS: u32 = 40;

fn animation() -> ModuleOptions {
    ModuleOptions::new(HashMap::from([
        ("kind".to_string(), DynamicValue::String("slide".into())),
        ("duration_ms".to_string(), DynamicValue::Number(200.0)),
        ("easing".to_string(), DynamicValue::String("linear".into())),
    ]))
}

fn sliding_bar(edge: Edge) -> BarConfig {
    BarConfig::default()
        .with_edge(edge)
        .with_size(BarSize::Pixels(THICKNESS))
        .with_animation(animation())
}

/// A state with the animated bar `main` on DP-1, configured and shown.
pub(super) fn with_bar(fake: &Fake, edge: Edge) -> WaylandState {
    let mut state = fake.state(Paint::Composite);
    let bar = sliding_bar(edge);
    state
        .hub
        .config_tx()
        .send(Config::default().with_bars(BarsConfig::new(vec![bar.clone()])))
        .expect("config");
    let mut open = fake.bar("DP-1", 1);
    open.geometry = BarGeometry::from_bar(&bar, 5);
    state.bars.push(open);
    state
}

pub(super) fn states(visibility: Visibility) -> BarStatesMap {
    let site = BarSite::new(BarName::main(), MonitorId::new("DP-1"));
    BarStatesMap::from([(site, BarState::new(visibility))])
}

pub(super) fn sent(requests: &[Request], object: u32, opcode: u16) -> Vec<Request> {
    requests
        .iter()
        .filter(|request| request.object == object && request.opcode == opcode)
        .copied()
        .collect()
}

/// The margins (top, right, bottom, left) of the last `set_margin` in `requests`.
pub(super) fn last_margin(requests: &[Request], layer_surface: u32) -> [i32; 4] {
    let request = sent(requests, layer_surface, SET_MARGIN)
        .pop()
        .expect("a set_margin");
    request
        .args
        .map(|word| i32::from_ne_bytes(word.to_ne_bytes()))
}

/// The exclusive zones set on `layer_surface`, in order.
fn zones(requests: &[Request], layer_surface: u32) -> Vec<i32> {
    sent(requests, layer_surface, SET_ZONE)
        .iter()
        .map(|request| i32::from_ne_bytes(request.arg.to_ne_bytes()))
        .collect()
}

/// The top margins set on `layer_surface`, in order.
pub(super) fn top_margins(requests: &[Request], layer_surface: u32) -> Vec<i32> {
    sent(requests, layer_surface, SET_MARGIN)
        .iter()
        .map(|request| i32::from_ne_bytes(request.args[0].to_ne_bytes()))
        .collect()
}

pub(super) fn after(origin: Instant, millis: u64) -> Instant {
    origin
        .checked_add(Duration::from_millis(millis))
        .expect("an instant")
}

pub(super) fn clock(fake: &Fake, now: Instant) -> SlideClock<'_> {
    SlideClock::new(now, &fake.queue_handle)
}

pub(super) fn hide(state: &mut WaylandState, fake: &Fake, now: Instant) {
    state.apply_bar_states_at(&states(Visibility::Hidden), &clock(fake, now));
}

pub(super) fn show(state: &mut WaylandState, fake: &Fake, now: Instant) {
    state.apply_bar_states_at(&states(Visibility::Shown), &clock(fake, now));
}

/// A hide on a top bar moves it up through its edge by its margin, and unmaps it only at the end.
#[test]
fn a_top_bar_slides_up_and_is_unmapped_at_the_end() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Edge::Top);
    let (surface, layer) = (id(&state.bars[0].surface), id(&state.bars[0].layer_surface));
    let origin = Instant::now();
    fake.requests();

    hide(&mut state, &fake, origin);
    let started = fake.requests();
    assert_eq!(state.bars[0].visibility, Visibility::Hidden);
    assert!(sent(&started, surface, ATTACH).is_empty(), "still mapped");
    assert_eq!(last_margin(&started, layer), [0, 0, 0, 0]);

    state.step_slide(0, &clock(&fake, after(origin, 100)));
    assert_eq!(last_margin(&fake.requests(), layer), [-20, 0, 0, 0]);

    state.step_slide(0, &clock(&fake, after(origin, 200)));
    let ended = fake.requests();
    assert_eq!(sent(&ended, surface, ATTACH)[0].arg, 0, "unmapped");
    assert_eq!(last_margin(&ended, layer), [0, 0, 0, 0], "back at rest");
    assert!(state.bars[0].slide.is_none());
}

/// A left bar slides left: its left margin goes negative, nothing else moves.
#[test]
fn a_left_bar_slides_left() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Edge::Left);
    let layer = id(&state.bars[0].layer_surface);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    fake.requests();

    state.step_slide(0, &clock(&fake, after(origin, 100)));

    assert_eq!(last_margin(&fake.requests(), layer), [0, 0, 0, -20]);
}

/// When the transition of 200 ms under way started: 300 ms before its deadline.
pub(super) fn started(state: &WaylandState) -> Instant {
    state
        .next_slide_deadline()
        .and_then(|deadline| deadline.checked_sub(Duration::from_millis(300)))
        .expect("a transition")
}

/// A show after a hide slides back in from past the edge to its rest.
#[test]
fn a_hidden_bar_slides_in_from_past_its_edge() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Edge::Top);
    let layer = id(&state.bars[0].layer_surface);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 200)));
    fake.requests();

    show(&mut state, &fake, after(origin, 1000));

    assert_eq!(state.bars[0].configure, ConfigureGate::Pending);
    assert_eq!(state.next_slide_deadline(), None, "nothing is attached yet");
    fake.requests();
    fake.configure_bar(&mut state, Size::new(0, THICKNESS));
    assert_eq!(
        last_margin(&fake.requests(), layer),
        [-40, 0, 0, 0],
        "starts off the output"
    );
    let start = started(&state);
    state.step_slide(0, &clock(&fake, after(start, 100)));
    assert_eq!(last_margin(&fake.requests(), layer), [-20, 0, 0, 0]);
    state.step_slide(0, &clock(&fake, after(start, 200)));
    assert_eq!(last_margin(&fake.requests(), layer), [0, 0, 0, 0]);
    assert!(state.bars[0].slide.is_none());
}

/// A toggle mid-slide turns around from where the bar is, and the zone changes once per
/// transition: released at the hide, restored at the show.
#[test]
fn a_toggle_mid_slide_reverses_without_a_jump_and_changes_the_zone_once_each_way() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Edge::Top);
    let layer = id(&state.bars[0].layer_surface);
    let origin = Instant::now();
    fake.requests();

    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 100)));
    show(&mut state, &fake, after(origin, 100));
    state.step_slide(0, &clock(&fake, after(origin, 125)));
    state.step_slide(0, &clock(&fake, after(origin, 150)));

    let requests = fake.requests();
    assert_eq!(
        zones(&requests, layer),
        [0, 40],
        "released once, restored once"
    );
    let margins = top_margins(&requests, layer);
    // The bar at -20 when it turns around, with the held frames' step in between, then back.
    assert_eq!(margins, [0, -20, -20, -20, -15, -10]);
    assert!(
        state.bars[0].slide.is_some(),
        "the reversal takes the 100 ms already spent"
    );
    assert_eq!(state.bars[0].visibility, Visibility::Shown);
}

/// Without a frame callback the slide is forced to its end when the deadline passes.
#[test]
fn a_slide_with_no_frame_callbacks_reaches_its_end_state_at_the_deadline() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Edge::Top);
    let surface = id(&state.bars[0].surface);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    fake.requests();

    assert_eq!(state.next_slide_deadline(), Some(after(origin, 300)));
    state.expire_slides(after(origin, 299));
    assert!(state.bars[0].slide.is_some());
    state.expire_slides(after(origin, 300));

    let requests = fake.requests();
    assert!(state.bars[0].slide.is_none());
    assert_eq!(sent(&requests, surface, ATTACH)[0].arg, 0, "unmapped");
    assert_eq!(state.next_slide_deadline(), None);
}

/// One frame callback is asked for per slide, however many times it turns around.
#[test]
fn a_slide_asks_for_one_frame_callback_at_a_time() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Edge::Top);
    let surface = id(&state.bars[0].surface);
    let origin = Instant::now();
    fake.requests();

    hide(&mut state, &fake, origin);
    show(&mut state, &fake, after(origin, 50));
    hide(&mut state, &fake, after(origin, 60));

    let requests = fake.requests();
    assert_eq!(sent(&requests, surface, FRAME).len(), 1);
    assert_eq!(sent(&requests, surface, COMMIT).len(), 4);
}

/// An animating-out bar takes no pointer input, and the bar takes it back when it shows.
#[test]
fn a_bar_sliding_out_takes_no_pointer_input() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Edge::Top);
    let surface = id(&state.bars[0].surface);
    let origin = Instant::now();
    fake.requests();

    hide(&mut state, &fake, origin);
    let hidden = fake.requests();
    show(&mut state, &fake, after(origin, 10));
    let shown = fake.requests();

    let region = sent(&hidden, surface, SET_INPUT_REGION);
    assert_eq!(region.len(), 1);
    assert_ne!(region[0].arg, 0, "an empty region");
    let back = sent(&shown, surface, SET_INPUT_REGION);
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].arg, 0, "the default region");
}

/// A bar that is not told to slide keeps the instant hide.
#[test]
fn a_bar_with_no_animation_unmaps_at_once() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Composite);
    state.bars.push(fake.bar("DP-1", 1));
    let surface = id(&state.bars[0].surface);
    fake.requests();

    hide(&mut state, &fake, Instant::now());

    let requests = fake.requests();
    assert_eq!(sent(&requests, surface, ATTACH)[0].arg, 0);
    assert!(state.bars[0].slide.is_none());
}

/// With a frame limit, callbacks that arrive sooner than `1 / fps_limit` leave the bar where it
/// is and still ask for the next callback; the slide ends on time.
#[test]
fn callbacks_faster_than_the_frame_limit_do_not_move_the_bar() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Edge::Top);
    let rendering = RenderingMode::Immediate {
        fps_limit: Some(20),
    };
    state.hub.config_tx().send_modify(|config| {
        *config = config.clone().with_rendering(rendering);
    });
    let layer = id(&state.bars[0].layer_surface);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    fake.requests();

    for millis in [10, 20, 30, 40] {
        state.step_slide(0, &clock(&fake, after(origin, millis)));
    }
    assert!(top_margins(&fake.requests(), layer).is_empty(), "held back");

    state.step_slide(0, &clock(&fake, after(origin, 50)));
    assert_eq!(top_margins(&fake.requests(), layer), [-10]);
    state.step_slide(0, &clock(&fake, after(origin, 200)));
    assert!(state.bars[0].slide.is_none(), "ended at the duration");
}

/// A free bar keeps ignoring the other bars' zones while it hides and when it shows again, so it
/// does not jump by their thickness mid-slide.
#[test]
fn a_free_bar_never_sends_a_zone_of_zero_while_it_slides() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Edge::Top);
    let free = sliding_bar(Edge::Top).with_exclusive(Exclusivity::Free);
    state.bars[0].geometry = BarGeometry::from_bar(&free, 5);
    let layer = id(&state.bars[0].layer_surface);
    let origin = Instant::now();
    fake.requests();

    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 200)));
    show(&mut state, &fake, after(origin, 300));

    assert_eq!(zones(&fake.requests(), layer), [-1, -1]);
}

/// A box at the centre whose animation is `kind`, sliding through `direction` when it has one.
fn centred(fake: &Fake, direction: Option<&str>) -> WaylandState {
    let mut animation = animation();
    if let Some(direction) = direction {
        let direction = DynamicValue::String(direction.into());
        animation = ModuleOptions::new(HashMap::from([("direction".to_string(), direction)]))
            .merged_over(&animation);
    }
    let placement = Placement::new(
        Anchor::Center,
        Extents::new(Extent::Pixels(THICKNESS), Extent::Pixels(THICKNESS)),
    );
    let mut state = with_bar(fake, Edge::Top);
    let bar = BarConfig::default()
        .with_placement(placement)
        .with_exclusive(Exclusivity::Free)
        .with_animation(animation);
    state.bars[0].geometry = BarGeometry::from_bar(&bar, 5);
    state
        .hub
        .config_tx()
        .send(Config::default().with_bars(BarsConfig::new(vec![bar])))
        .expect("config");
    state
}

/// With no `direction` a centred surface has no side to leave through: its slide is dropped, so
/// a hide unmaps it at once, and that is warned about once.
#[test]
fn a_centred_surface_without_a_direction_does_not_slide() {
    let fake = Fake::new();
    let mut state = centred(&fake, None);
    let surface = id(&state.bars[0].surface);
    fake.requests();

    let logs = cranky_test_utils::capture_logs(|| {
        for _ in 0..2 {
            hide(&mut state, &fake, Instant::now());
            show(&mut state, &fake, Instant::now());
        }
    });

    assert!(state.bars[0].slide.is_none());
    assert_eq!(
        sent(&fake.requests(), surface, ATTACH)[0].arg,
        0,
        "unmapped"
    );
    assert_eq!(logs.matches("needs `direction`").count(), 1, "{logs}");
}

#[test]
fn a_centred_surface_with_a_direction_slides() {
    let fake = Fake::new();
    let mut state = centred(&fake, Some("bottom"));

    hide(&mut state, &fake, Instant::now());

    assert!(state.bars[0].slide.is_some());
}
