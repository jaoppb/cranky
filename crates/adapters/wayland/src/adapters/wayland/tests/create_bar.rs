//! `WaylandState::create_bars`: which outputs get which bars, in which order, the globals and memory
//! it needs, and the layer surface and scale a new bar gets.

use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::tests::fixture::wire::id;
use crate::adapters::wayland::tests::fixture::{Fake, lose_runtime_dir};
use crate::adapters::wayland::types::ConfigureGate;
use crate::ports::DisplayServerError;
use cranky_config::domain::{
    BarAlign, BarConfig, BarLayer, BarLength, BarName, BarSize, BarsConfig, Config, Edge,
    Exclusivity, MonitorPatterns, PopupEmbed,
};
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::{Scale, Size};

/// `zwlr_layer_surface_v1.{set_size,set_anchor,set_exclusive_zone,set_margin}`.
const SET_SIZE: u16 = 0;
const SET_ANCHOR: u16 = 1;
const SET_EXCLUSIVE_ZONE: u16 = 2;
const SET_MARGIN: u16 = 3;
const SET_KEYBOARD_INTERACTIVITY: u16 = 4;
const SET_EXCLUSIVE_EDGE: u16 = 9;
/// `zwlr_layer_shell_v1.get_layer_surface`.
const GET_LAYER_SURFACE: u16 = 0;
/// `wl_surface.{commit,set_buffer_scale}`.
const COMMIT: u16 = 6;
const SET_BUFFER_SCALE: u16 = 8;

/// Adds `output`'s global id and name to `state`.
fn with_output(fake: &Fake, state: &mut WaylandState, output: (u32, &str)) {
    state.outputs.push(fake.output_info(output.0, output.1));
}

fn create(fake: &Fake, state: &mut WaylandState) -> Result<(), DisplayServerError> {
    state.create_bars(&fake.queue_handle)
}

/// Unbinds what a bar needs from a state.
type Unbind = fn(&mut WaylandState);

fn reason(result: Result<(), DisplayServerError>) -> String {
    match result {
        Err(DisplayServerError::ConnectionFailed { reason }) => reason,
        other => panic!("expected a connection failure, got {other:?}"),
    }
}

/// An unnamed output waits for its name, and an output keeps its one bar.
#[test]
fn unnamed_output_or_one_with_a_bar_gets_no_new_bar() {
    let fake = Fake::new();
    let mut state = fake.state(PopupEmbed::Composite);
    with_output(&fake, &mut state, (7, ""));
    create(&fake, &mut state).expect("unnamed output skipped");
    assert!(state.bars.is_empty());
    with_output(&fake, &mut state, (8, "DP-1"));
    state.bars.push(fake.bar("DP-1", 1));
    create(&fake, &mut state).expect("existing bar kept");
    assert_eq!(state.bars.len(), 1);
    assert_eq!(state.bars[0].width, 1);
}

/// A missing global fails with its name, checked in a fixed order, and a
/// buffer that cannot be allocated fails as an internal error.
#[test]
fn missing_globals_or_memory_fail_without_a_bar() {
    let fake = Fake::new();
    let unbinds: [(Unbind, &str); 4] = [
        (|state| state.compositor = None, "Compositor not bound"),
        (|state| state.layer_shell = None, "Layer shell not bound"),
        (|state| state.shm = None, "SHM not bound"),
        (
            |state| (state.compositor, state.shm) = (None, None),
            "Compositor not bound",
        ),
    ];
    for (unbind, expected) in unbinds {
        let mut state = fake.state(PopupEmbed::Composite);
        with_output(&fake, &mut state, (7, "DP-1"));
        unbind(&mut state);
        assert_eq!(reason(create(&fake, &mut state)), expected);
        assert!(state.bars.is_empty());
    }
    let mut state = fake.state(PopupEmbed::Composite);
    with_output(&fake, &mut state, (7, "DP-1"));
    lose_runtime_dir(&mut state);
    let result = create(&fake, &mut state);
    assert!(matches!(result, Err(DisplayServerError::Internal(_))));
    assert!(state.bars.is_empty());
}

/// A new bar is anchored to the top edge at the config height with its
/// exclusive zone, at the output's scale, which it publishes.
#[test]
fn new_bar_is_anchored_sized_and_publishes_its_scale() {
    let fake = Fake::new();
    let mut state = fake.state(PopupEmbed::Composite);
    with_output(&fake, &mut state, (7, "DP-1"));
    state.outputs[0].scale = 2;
    fake.requests();
    create(&fake, &mut state).expect("bar created");
    let bar = &state.bars[0];
    let geometry = (bar.output_name.as_str(), bar.width, bar.height, bar.scale);
    assert_eq!(geometry, ("DP-1", 1920, 30, 2));
    assert_eq!(bar.configure, ConfigureGate::Pending);
    let scales = state.hub.monitor_scales_rx().borrow().clone();
    assert_eq!(scales.get(&MonitorId::new("DP-1")), Some(&Scale::new(2.0)));
    let (surface, layer_surface) = (id(&bar.surface), id(&bar.layer_surface));
    let expected = vec![
        (surface, SET_BUFFER_SCALE, [2, 0, 0, 0]),
        (layer_surface, SET_ANCHOR, [13, 0, 0, 0]),
        (layer_surface, SET_SIZE, [0, 30, 0, 0]),
        (layer_surface, SET_MARGIN, [0; 4]),
        (layer_surface, SET_EXCLUSIVE_ZONE, [30, 0, 0, 0]),
        (layer_surface, SET_KEYBOARD_INTERACTIVITY, [0; 4]),
        (surface, COMMIT, [0; 4]),
    ];
    assert_eq!(sent_to(&fake, [surface, layer_surface]), expected);
}

/// Each request flushed since the last call to one of `objects`, as
/// `(object, opcode, first argument words)`.
fn sent_to(fake: &Fake, objects: [u32; 2]) -> Vec<(u32, u16, [u32; 4])> {
    fake.requests()
        .iter()
        .filter(|request| objects.contains(&request.object))
        .map(|request| (request.object, request.opcode, request.args))
        .collect()
}

/// A bar called `name` on `edge`, 30 thick.
fn bar_on(name: &str, edge: Edge) -> BarConfig {
    let name = BarName::new(name).expect("valid name");
    BarConfig::named(name)
        .with_edge(edge)
        .with_size(BarSize::Pixels(30))
}

/// What opening `bars` on `fake` sends: the requests to the new layer
/// surface, and the layer `get_layer_surface` asked for.
fn open(fake: &Fake, bars: Vec<BarConfig>) -> (Vec<(u16, [u32; 4])>, u32) {
    let mut state = fake.state(PopupEmbed::Composite);
    with_output(fake, &mut state, (7, "DP-1"));
    let config = Config::default().with_bars(BarsConfig::new(bars));
    state.hub.config_tx().send(config).expect("config");
    fake.requests();
    create(fake, &mut state).expect("bar created");
    let layer_surface = id(&state.bars[0].layer_surface);
    let requests = fake.requests();
    let layer = requests
        .iter()
        .find(|request| {
            request.object == fake.layer_shell_id()
                && request.opcode == GET_LAYER_SURFACE
                && request.arg == layer_surface
        })
        .map(|request| request.args[3])
        .expect("get_layer_surface");
    let sent = requests
        .iter()
        .filter(|request| request.object == layer_surface)
        .map(|request| (request.opcode, request.args))
        .collect();
    (sent, layer)
}

const TOP: u32 = 1;
const BOTTOM: u32 = 2;
const LEFT: u32 = 4;
const RIGHT: u32 = 8;
const LAYER_TOP: u32 = 2;
const LAYER_OVERLAY: u32 = 3;

/// A left bar 200 long aligned to the start is anchored to the left edge and
/// the top corner, sized by its width, and bound to the left edge for its zone.
#[test]
fn vertical_bar_with_a_start_aligned_length_names_its_exclusive_edge() {
    let fake = Fake::new();
    let bar = bar_on("side", Edge::Left)
        .with_length(BarLength::Pixels(200))
        .with_align(BarAlign::Start);
    let (sent, layer) = open(&fake, vec![bar]);
    assert_eq!(layer, LAYER_TOP);
    assert_eq!(
        sent,
        vec![
            (SET_ANCHOR, [LEFT | TOP, 0, 0, 0]),
            (SET_SIZE, [30, 200, 0, 0]),
            (SET_MARGIN, [0; 4]),
            (SET_EXCLUSIVE_ZONE, [30, 0, 0, 0]),
            (SET_KEYBOARD_INTERACTIVITY, [0; 4]),
            (SET_EXCLUSIVE_EDGE, [LEFT, 0, 0, 0]),
        ]
    );
}

/// A bar that is not exclusive, on the overlay layer at the bottom, is
/// created on that layer anchored to the bottom edge, and reserves nothing.
#[test]
fn free_overlay_bar_is_created_on_its_layer_and_reserves_nothing() {
    let fake = Fake::new();
    let bar = bar_on("float", Edge::Bottom)
        .with_layer(BarLayer::Overlay)
        .with_exclusive(Exclusivity::Free);
    let (sent, layer) = open(&fake, vec![bar]);
    assert_eq!(layer, LAYER_OVERLAY);
    assert_eq!(sent[0], (SET_ANCHOR, [BOTTOM | LEFT | RIGHT, 0, 0, 0]));
    assert_eq!(sent[1], (SET_SIZE, [0, 30, 0, 0]));
    assert_eq!(sent[3], (SET_EXCLUSIVE_ZONE, [u32::MAX, 0, 0, 0]), "-1");
    assert_eq!(sent[4], (SET_KEYBOARD_INTERACTIVITY, [0; 4]));
    assert_eq!(sent.len(), 5, "no exclusive edge for a free zone");
}

/// A state with `outputs` (named DP-1... by their order of the global ids) and `bars` configured.
fn state_with(fake: &Fake, outputs: &[&str], bars: Vec<BarConfig>) -> WaylandState {
    let mut state = fake.state(PopupEmbed::Composite);
    for (global, name) in (7..).zip(outputs) {
        with_output(fake, &mut state, (global, name));
    }
    let config = Config::default().with_bars(BarsConfig::new(bars));
    state.hub.config_tx().send(config).expect("config");
    state
}

/// The `(bar, output)` of every bar `state` has, in creation order.
fn opened(state: &WaylandState) -> Vec<(&str, &str)> {
    state
        .bars
        .iter()
        .map(|bar| (bar.bar_name.as_str(), bar.output_name.as_str()))
        .collect()
}

/// With several bars on one output each gets its own surface, opened by ascending order, then
/// name.
#[test]
fn every_bar_gets_its_own_surface_opened_by_order_then_name() {
    let fake = Fake::new();
    let bars = vec![
        bar_on("aaa", Edge::Top).with_order(1),
        bar_on("zzz", Edge::Right).with_order(0),
        bar_on("yyy", Edge::Bottom).with_order(0),
    ];
    let mut state = state_with(&fake, &["DP-1"], bars);

    create(&fake, &mut state).expect("bars created");

    let expected = vec![("yyy", "DP-1"), ("zzz", "DP-1"), ("aaa", "DP-1")];
    assert_eq!(opened(&state), expected);
}

/// A bar's `monitors` patterns pick the outputs it opens on; an output a bar rejects gets none
/// of it, and an unset `monitors` means every output.
#[test]
fn monitor_patterns_select_the_outputs_of_each_bar() {
    let fake = Fake::new();
    let matching = |name: &str, patterns: &[&str]| {
        let patterns = patterns.iter().map(|pattern| (*pattern).to_string());
        bar_on(name, Edge::Top).with_monitors(MonitorPatterns::new(patterns.collect()))
    };
    let bars = vec![
        matching("dps", &["DP-*", "!DP-2"]),
        matching("not_hdmi", &["!HDMI-A-1"]),
        bar_on("everywhere", Edge::Bottom),
    ];
    let mut state = state_with(&fake, &["DP-1", "DP-2", "HDMI-A-1"], bars);

    create(&fake, &mut state).expect("bars created");

    let mut sites = opened(&state);
    sites.sort_unstable();
    let expected = vec![
        ("dps", "DP-1"),
        ("everywhere", "DP-1"),
        ("everywhere", "DP-2"),
        ("everywhere", "HDMI-A-1"),
        ("not_hdmi", "DP-1"),
        ("not_hdmi", "DP-2"),
    ];
    assert_eq!(sites, expected);
}

/// Creating again opens only what is missing: a bar already on an output is not doubled, an output
/// that appears later gets its bars.
#[test]
fn a_later_output_gets_its_bars_and_an_open_bar_is_not_doubled() {
    let fake = Fake::new();
    let bars = vec![bar_on("one", Edge::Top), bar_on("two", Edge::Bottom)];
    let mut state = state_with(&fake, &["DP-1"], bars);
    create(&fake, &mut state).expect("first output");
    assert_eq!(state.bars.len(), 2);

    with_output(&fake, &mut state, (8, "DP-2"));
    create(&fake, &mut state).expect("second output");

    assert_eq!(state.bars.len(), 4);
    let two = BarName::new("two").expect("valid name");
    assert_eq!(state.bar_position(&two, "DP-2"), Some(3));
    assert_eq!(state.bar_position(&two, "DP-1"), Some(1));
}

/// Below layer-shell 5 the corner anchors are kept, no edge is named, and a
/// warning says the zone is not reserved.
#[test]
fn old_layer_shell_keeps_the_anchors_and_warns_about_the_zone() {
    let fake = Fake::with_layer_shell_version(4);
    let bar = bar_on("end", Edge::Top)
        .with_length(BarLength::Pixels(200))
        .with_align(BarAlign::End);
    let logs = cranky_test_utils::capture_logs(|| {
        let (sent, _) = open(&fake, vec![bar]);
        assert_eq!(sent[0], (SET_ANCHOR, [TOP | RIGHT, 0, 0, 0]));
        assert!(sent.iter().all(|(opcode, _)| *opcode != SET_EXCLUSIVE_EDGE));
    });
    assert!(logs.contains("reserves no space"), "{logs}");
    assert!(logs.contains("version 5, found 4"), "{logs}");
}

/// An `auto` bar opens 30 thick and a percentage bar fills its edge until the output's size is
/// known, with no warning: both follow once it is.
#[test]
fn auto_size_and_percentage_length_open_as_defaults_until_measured() {
    let fake = Fake::new();
    let logs = cranky_test_utils::capture_logs(|| {
        let bar = bar_on("later", Edge::Top)
            .with_size(BarSize::Auto)
            .with_length(BarLength::Percent(50.0));
        let (sent, _) = open(&fake, vec![bar]);
        assert_eq!(sent[0], (SET_ANCHOR, [TOP | LEFT | RIGHT, 0, 0, 0]));
        assert_eq!(sent[1], (SET_SIZE, [0, 30, 0, 0]));
    });
    assert!(!logs.contains("not supported"), "{logs}");
}

/// A bar opened on an output whose logical size is known gets its percentage in pixels.
#[test]
fn percentage_length_opens_at_the_logical_size_of_its_output() {
    let fake = Fake::new();
    let bar = bar_on("later", Edge::Top).with_length(BarLength::Percent(50.0));
    let mut state = state_with(&fake, &["DP-1"], vec![bar]);
    state.outputs[0].extent.set_logical(Size::new(1000, 800));
    create(&fake, &mut state).expect("bar created");
    assert_eq!(state.bars[0].geometry.requested_size(), Size::new(500, 30));
}
