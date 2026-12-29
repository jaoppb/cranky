//! A surface shown from hidden takes its measure first: a hidden bar only records what its content
//! asks for, the show asks the compositor for it once and attaches nothing of another size, and
//! the transition in starts with the first buffer.

use crate::adapters::wayland::bar_geometry::BarGeometry;
use crate::adapters::wayland::bar_sizing::BarSizing;
use crate::adapters::wayland::command::SurfaceCommand;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::handle_cmd;
use crate::adapters::wayland::tests::bar_resize::{pass, with_bar};
use crate::adapters::wayland::tests::bar_slide::{ATTACH, COMMIT, hide, last_margin, sent, show};
use crate::adapters::wayland::tests::fixture::wire::{Request, id};
use crate::adapters::wayland::tests::fixture::{Fake, solid};
use crate::adapters::wayland::types::{ConfigureGate, Resume};
use crate::adapters::wayland::unmap_barrier::{LayerContent, UnmapSync};
use cranky_config::domain::{
    BarConfig, BarLayer, BarName, BarOverrides, BarRule, BarSize, BarsConfig, Config, Edge,
    Visibility,
};
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
use cranky_primitives::{DynamicValue, ModuleId, ModuleOptions, MonitorFocus, MonitorId};
use std::collections::HashMap;
use std::time::Instant;
use wayland_client::Dispatch;
use wayland_client::protocol::wl_callback::{self, WlCallback};

/// `zwlr_layer_surface_v1.{set_size,set_margin,set_layer}`.
const SET_SIZE: u16 = 0;
const SET_MARGIN: u16 = 3;
const SET_LAYER: u16 = 8;

/// The width of the output every bar here is on.
const WIDTH: u32 = 1000;

fn auto_bar() -> BarConfig {
    BarConfig::named(BarName::main()).with_size(BarSize::Auto)
}

/// The wire ids of the bar's surface and layer surface.
fn objects(state: &WaylandState) -> (u32, u32) {
    let bar = &state.bars[0];
    (id(&bar.surface), id(&bar.layer_surface))
}

/// An `auto` bar that started hidden and whose creation commit is not yet answered.
fn started_hidden(fake: &Fake, bar: &BarConfig) -> (WaylandState, Config) {
    let (mut state, config) = with_bar(fake, bar);
    state.hub.config_tx().send(config.clone()).expect("config");
    state.bars[0].visibility = Visibility::Hidden;
    state.bars[0].configure = ConfigureGate::Pending;
    (state, config)
}

/// Delivers the compositor's configure for a bar `height` thick.
fn configure(fake: &Fake, state: &mut WaylandState, height: u32) {
    cranky_test_utils::block_on(async {
        fake.configure_bar(state, Size::new(WIDTH, height));
    });
}

/// The root paints a frame `height` thick.
fn paint(fake: &Fake, state: &mut WaylandState, height: u32) {
    let buffer = PlacedBuffer::new(Position::new(0, 0), solid(WIDTH, height, [1; 4]));
    let frame = ModuleFrame::new(ModuleId::new(1), MonitorId::new("DP-1"), buffer);
    handle_cmd(state, &fake.queue_handle, &SurfaceCommand::new(frame, None)).expect("handled");
}

/// A render pass in which the root measured `height`.
fn measure(state: &mut WaylandState, config: &Config, height: u32) {
    pass((state, config), Some(Size::new(WIDTH, height)));
}

fn shows(fake: &Fake, state: &mut WaylandState) {
    cranky_test_utils::block_on(async { show(state, fake, Instant::now()) });
}

/// The sizes asked of the layer surface.
fn sizes(requests: &[Request], layer_surface: u32) -> Vec<[u32; 2]> {
    sent(requests, layer_surface, SET_SIZE)
        .iter()
        .map(|request| [request.args[0], request.args[1]])
        .collect()
}

fn attaches(requests: &[Request], surface: u32) -> usize {
    sent(requests, surface, ATTACH).len()
}

fn buffer_size(state: &WaylandState) -> (u32, u32) {
    let buffer = &state.bars[0].shm_buffer;
    (buffer.width(), buffer.height())
}

/// A hidden bar whose content measures another size, or whose rules ask for another layer, sends
/// nothing to its surfaces.
#[test]
fn a_hidden_bar_sends_nothing_for_what_it_records() {
    let fake = Fake::new();
    let overlay = BarOverrides::default().with_layer(BarLayer::Overlay);
    let unfocused = BarRule::new(None, Some(MonitorFocus::Focused), overlay).expect("a rule");
    let (mut state, config) = started_hidden(&fake, &auto_bar().with_rules(vec![unfocused]));
    configure(&fake, &mut state, 30);
    let (surface, layer_surface) = objects(&state);
    fake.requests();

    measure(&mut state, &config, 94);

    let touched: Vec<Request> = fake
        .requests()
        .into_iter()
        .filter(|request| request.object == surface || request.object == layer_surface)
        .collect();
    assert_eq!(touched, Vec::new());
}

/// The layer a hidden bar recorded is set when it is shown.
#[test]
fn a_show_moves_the_bar_to_the_recorded_layer() {
    let fake = Fake::new();
    let overlay = BarOverrides::default().with_layer(BarLayer::Overlay);
    let rule = BarRule::new(None, Some(MonitorFocus::Focused), overlay).expect("a rule");
    let (mut state, config) = started_hidden(&fake, &auto_bar().with_rules(vec![rule]));
    configure(&fake, &mut state, 30);
    measure(&mut state, &config, 30);
    let (_, layer_surface) = objects(&state);
    fake.requests();

    shows(&fake, &mut state);

    assert_eq!(sent(&fake.requests(), layer_surface, SET_LAYER).len(), 1);
    assert_eq!(state.bars[0].layer, BarLayer::Overlay);
}

/// First show on a held configure of another size: the measured size goes out with a commit and no
/// buffer. The frame held from the old size is not attached on the new configure; the root's
/// repaint at that size is the one buffer the bar maps with.
#[test]
fn a_first_show_asks_for_the_measured_size_before_it_attaches() {
    let fake = Fake::new();
    let (mut state, config) = started_hidden(&fake, &auto_bar());
    configure(&fake, &mut state, 30);
    measure(&mut state, &config, 94);
    paint(&fake, &mut state, 30);
    let (surface, layer_surface) = objects(&state);
    fake.requests();

    shows(&fake, &mut state);

    let shown = fake.requests();
    assert_eq!(sizes(&shown, layer_surface), vec![[0, 94]]);
    assert_eq!(sent(&shown, surface, COMMIT).len(), 1);
    assert_eq!(attaches(&shown, surface), 0, "nothing before the configure");

    configure(&fake, &mut state, 94);
    assert_eq!(
        attaches(&fake.requests(), surface),
        0,
        "not the 30 high one"
    );
    paint(&fake, &mut state, 94);

    assert_eq!(attaches(&fake.requests(), surface), 1);
    assert_eq!(buffer_size(&state), (WIDTH, 94));
}

/// A bar mapped, painted and hidden, the compositor having replied to the unmap.
fn mapped_then_hidden(fake: &Fake) -> (WaylandState, Config) {
    let (mut state, config) = started_hidden(fake, &auto_bar());
    state.bars[0].visibility = Visibility::Shown;
    configure(fake, &mut state, 30);
    measure(&mut state, &config, 30);
    paint(fake, &mut state, 30);
    hide(&mut state, fake, Instant::now());
    let barrier = state.bars[0].canvas.content.barrier().expect("a barrier");
    let barrier = barrier.clone();
    <WaylandState as Dispatch<WlCallback, UnmapSync>>::event(
        &mut state,
        &barrier,
        wl_callback::Event::Done { callback_data: 0 },
        &UnmapSync,
        fake.connection(),
        &fake.queue_handle,
    );
    (state, config)
}

/// After an unmap, the commit that asks for the configure already carries the measured size, and
/// the frame from before the hide, of another size, is not put back.
#[test]
fn a_second_show_asks_for_a_configure_at_the_measured_size() {
    let fake = Fake::new();
    let (mut state, config) = mapped_then_hidden(&fake);
    measure(&mut state, &config, 0);
    measure(&mut state, &config, 70);
    let (surface, layer_surface) = objects(&state);
    fake.requests();

    shows(&fake, &mut state);

    let shown = fake.requests();
    assert_eq!(sizes(&shown, layer_surface), vec![[0, 70]]);
    let size_at = shown
        .iter()
        .position(|request| request.object == layer_surface && request.opcode == SET_SIZE);
    let commit_at = shown
        .iter()
        .position(|request| request.object == surface && request.opcode == COMMIT);
    assert!(size_at < commit_at, "the first commit carries the size");
    assert_eq!(attaches(&shown, surface), 0);

    configure(&fake, &mut state, 70);
    assert_eq!(attaches(&fake.requests(), surface), 0, "nothing of 30 high");
    paint(&fake, &mut state, 70);

    assert_eq!(attaches(&fake.requests(), surface), 1, "the repaint alone");
}

/// A size that did not change waits for nothing: the buffer is attached in the show itself.
#[test]
fn a_show_at_the_same_size_attaches_on_the_held_configure() {
    let fake = Fake::new();
    let (mut state, config) = started_hidden(&fake, &auto_bar());
    configure(&fake, &mut state, 30);
    measure(&mut state, &config, 30);
    paint(&fake, &mut state, 30);
    let (surface, layer_surface) = objects(&state);
    fake.requests();

    shows(&fake, &mut state);

    let shown = fake.requests();
    assert_eq!(sizes(&shown, layer_surface), Vec::<[u32; 2]>::new());
    assert_eq!(attaches(&shown, surface), 1);
}

/// A show that overtakes the creation configure lets it pass before asking for the measured size,
/// so it cannot be taken for the answer and attach a buffer of the old one.
#[test]
fn a_show_before_the_creation_configure_still_attaches_only_the_measured_size() {
    let fake = Fake::new();
    let (mut state, config) = started_hidden(&fake, &auto_bar());
    measure(&mut state, &config, 94);
    paint(&fake, &mut state, 30);
    let (surface, layer_surface) = objects(&state);
    shows(&fake, &mut state);
    fake.requests();

    configure(&fake, &mut state, 30);

    let first = fake.requests();
    assert_eq!(sizes(&first, layer_surface), vec![[0, 94]]);
    assert_eq!(attaches(&first, surface), 0);
    assert_eq!(state.bars[0].configure, ConfigureGate::Pending);

    configure(&fake, &mut state, 94);
    paint(&fake, &mut state, 94);

    assert_eq!(attaches(&fake.requests(), surface), 1);
    assert_eq!(buffer_size(&state), (WIDTH, 94));
}

/// An `auto` bar that slides, hidden, its content since measured at 94.
fn sliding_hidden(fake: &Fake) -> WaylandState {
    let animation = ModuleOptions::new(HashMap::from([(
        "kind".to_string(),
        DynamicValue::String("slide".into()),
    )]));
    let bar = auto_bar().with_edge(Edge::Top).with_animation(animation);
    let (mut state, config) = started_hidden(fake, &bar);
    let sizing = BarSizing::new(None, Some(Size::new(WIDTH, 800)));
    state.bars[0].geometry = BarGeometry::from_bar_sized(&bar, 5, &sizing);
    state.hub.config_tx().send(config.clone()).expect("config");
    configure(fake, &mut state, 30);
    measure(&mut state, &config, 94);
    paint(fake, &mut state, 30);
    state
}

/// The transition in starts with the first buffer, the repaint after the configure, and travels
/// the size that was just applied.
#[test]
fn a_transition_in_starts_at_the_first_buffer() {
    let fake = Fake::new();
    let mut state = sliding_hidden(&fake);
    let (surface, layer_surface) = objects(&state);
    shows(&fake, &mut state);
    assert_eq!(
        state.next_slide_deadline(),
        None,
        "not started while waiting"
    );
    configure(&fake, &mut state, 94);
    assert_eq!(state.next_slide_deadline(), None, "no buffer yet");
    fake.requests();

    paint(&fake, &mut state, 94);

    let mapped = fake.requests();
    let attach_at = mapped
        .iter()
        .position(|request| request.object == surface && request.opcode == ATTACH)
        .expect("an attach");
    let start = &mapped[..attach_at];
    assert_eq!(last_margin(start, layer_surface), [-94, 0, 0, 0]);
    assert!(state.next_slide_deadline().is_some());
    assert_eq!(state.bars[0].resume, Resume::Nothing);
}

/// A hide before the first buffer makes no transition out: nothing was on the screen.
#[test]
fn a_hide_while_waiting_for_the_first_buffer_makes_no_transition() {
    let fake = Fake::new();
    let mut state = sliding_hidden(&fake);
    let (surface, layer_surface) = objects(&state);
    shows(&fake, &mut state);
    fake.requests();

    hide(&mut state, &fake, Instant::now());
    configure(&fake, &mut state, 94);

    let after = fake.requests();
    assert!(state.bars[0].slide.is_none());
    assert_eq!(sent(&after, layer_surface, SET_MARGIN).len(), 0);
    assert_eq!(
        sent(&after, surface, ATTACH)
            .iter()
            .filter(|request| request.arg != 0)
            .count(),
        0
    );
}

/// The frame from before the hide is put back only when it has the configured size.
#[test]
fn a_kept_frame_of_another_size_is_not_put_back() {
    let fake = Fake::new();
    let (mut state, _) = started_hidden(&fake, &auto_bar());
    state.bars[0].visibility = Visibility::Shown;
    configure(&fake, &mut state, 30);
    paint(&fake, &mut state, 2);
    let (surface, _) = objects(&state);
    hide(&mut state, &fake, Instant::now());
    state.bars[0].canvas.content = LayerContent::default();
    fake.requests();

    shows(&fake, &mut state);
    configure(&fake, &mut state, 30);

    assert_eq!(attaches(&fake.requests(), surface), 0);
}

/// A bar that turns around while still on the screen takes the recorded layer at once.
#[test]
fn a_turn_around_takes_the_recorded_layer() {
    let fake = Fake::new();
    let mut state = sliding_hidden(&fake);
    shows(&fake, &mut state);
    configure(&fake, &mut state, 94);
    paint(&fake, &mut state, 94);
    hide(&mut state, &fake, Instant::now());
    let overlay = BarOverrides::default().with_layer(BarLayer::Overlay);
    let rule = BarRule::new(None, Some(MonitorFocus::Focused), overlay).expect("a rule");
    let config =
        Config::default().with_bars(BarsConfig::new(vec![auto_bar().with_rules(vec![rule])]));
    measure(&mut state, &config, 94);
    let (_, layer_surface) = objects(&state);
    fake.requests();

    shows(&fake, &mut state);

    assert_eq!(sent(&fake.requests(), layer_surface, SET_LAYER).len(), 1);
}

/// A fixed bar at its first map, whose root draws 2 px past it, maps once: the surface that holds
/// the strip is asked for, and nothing is attached until it is configured.
#[test]
fn a_fixed_bar_with_an_overhang_maps_once_at_the_surface_size() {
    let fake = Fake::new();
    let (mut state, _) = started_hidden(&fake, &BarConfig::named(BarName::main()));
    let sizing = BarSizing::new(None, Some(Size::new(WIDTH, 800)));
    let fixed = BarConfig::named(BarName::main());
    state.bars[0].geometry = BarGeometry::from_bar_sized(&fixed, 5, &sizing);
    configure(&fake, &mut state, 30);
    let buffer = PlacedBuffer::new(Position::new(0, 0), solid(WIDTH, 32, [1; 4]));
    let frame = ModuleFrame::new(ModuleId::new(1), MonitorId::new("DP-1"), buffer);
    let command = SurfaceCommand::new(frame.with_overhang(2), None);
    let (surface, layer_surface) = objects(&state);
    fake.requests();

    shows(&fake, &mut state);
    handle_cmd(&mut state, &fake.queue_handle, &command).expect("handled");

    let asked = fake.requests();
    assert_eq!(sizes(&asked, layer_surface), vec![[0, 32]]);
    assert_eq!(attaches(&asked, surface), 0, "not on the 30 high surface");

    configure(&fake, &mut state, 32);

    assert_eq!(attaches(&fake.requests(), surface), 1);
    assert_eq!(buffer_size(&state), (WIDTH, 32));
}
