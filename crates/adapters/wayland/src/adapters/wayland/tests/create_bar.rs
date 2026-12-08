//! `WaylandState::create_bar`: which outputs get a bar, the globals and memory
//! it needs, and the layer surface and scale a new bar gets.

use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::tests::fixture::wire::id;
use crate::adapters::wayland::tests::fixture::{Fake, lose_runtime_dir};
use crate::adapters::wayland::types::ConfigureGate;
use crate::ports::DisplayServerError;
use cranky_config::domain::{
    BarAlign, BarConfig, BarLayer, BarLength, BarName, BarSize, BarsConfig, Config, Edge,
    Exclusivity, PopupEmbed,
};
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::Scale;
use wayland_client::protocol::wl_output::WlOutput;

/// `zwlr_layer_surface_v1.{set_size,set_anchor,set_exclusive_zone,set_margin}`.
const SET_SIZE: u16 = 0;
const SET_ANCHOR: u16 = 1;
const SET_EXCLUSIVE_ZONE: u16 = 2;
const SET_MARGIN: u16 = 3;
const SET_EXCLUSIVE_EDGE: u16 = 9;
/// `zwlr_layer_shell_v1.get_layer_surface`.
const GET_LAYER_SURFACE: u16 = 0;
/// `wl_surface.{commit,set_buffer_scale}`.
const COMMIT: u16 = 6;
const SET_BUFFER_SCALE: u16 = 8;

/// Adds `output`'s global id and name to `state` and returns its `wl_output`.
fn with_output(fake: &Fake, state: &mut WaylandState, output: (u32, &str)) -> WlOutput {
    let info = fake.output_info(output.0, output.1);
    let wl_output = info.output.clone();
    state.outputs.push(info);
    wl_output
}

fn create(
    fake: &Fake,
    state: &mut WaylandState,
    output: &WlOutput,
) -> Result<(), DisplayServerError> {
    state.create_bar(output, &fake.queue_handle)
}

/// Unbinds what a bar needs from a state.
type Unbind = fn(&mut WaylandState);

fn reason(result: Result<(), DisplayServerError>) -> String {
    match result {
        Err(DisplayServerError::ConnectionFailed { reason }) => reason,
        other => panic!("expected a connection failure, got {other:?}"),
    }
}

#[test]
fn output_the_state_does_not_know_fails() {
    let fake = Fake::new();
    let mut state = fake.state(PopupEmbed::Composite);
    let output = fake.output_info(7, "DP-1").output;
    assert_eq!(
        reason(create(&fake, &mut state, &output)),
        "Output not found"
    );
}

/// An unnamed output waits for its name, and an output keeps its one bar.
#[test]
fn unnamed_output_or_one_with_a_bar_gets_no_new_bar() {
    let fake = Fake::new();
    let mut state = fake.state(PopupEmbed::Composite);
    let unnamed = with_output(&fake, &mut state, (7, ""));
    create(&fake, &mut state, &unnamed).expect("unnamed output skipped");
    assert!(state.bars.is_empty());
    let named = with_output(&fake, &mut state, (8, "DP-1"));
    state.bars.push(fake.bar("DP-1", 1));
    create(&fake, &mut state, &named).expect("existing bar kept");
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
        let output = with_output(&fake, &mut state, (7, "DP-1"));
        unbind(&mut state);
        assert_eq!(reason(create(&fake, &mut state, &output)), expected);
        assert!(state.bars.is_empty());
    }
    let mut state = fake.state(PopupEmbed::Composite);
    let output = with_output(&fake, &mut state, (7, "DP-1"));
    lose_runtime_dir(&mut state);
    let result = create(&fake, &mut state, &output);
    assert!(matches!(result, Err(DisplayServerError::Internal(_))));
    assert!(state.bars.is_empty());
}

/// A new bar is anchored to the top edge at the config height with its
/// exclusive zone, at the output's scale, which it publishes.
#[test]
fn new_bar_is_anchored_sized_and_publishes_its_scale() {
    let fake = Fake::new();
    let mut state = fake.state(PopupEmbed::Composite);
    let output = with_output(&fake, &mut state, (7, "DP-1"));
    state.outputs[0].scale = 2;
    fake.requests();
    create(&fake, &mut state, &output).expect("bar created");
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
    let output = with_output(fake, &mut state, (7, "DP-1"));
    let config = Config::default().with_bars(BarsConfig::new(bars));
    state.hub.config_tx().send(config).expect("config");
    fake.requests();
    create(fake, &mut state, &output).expect("bar created");
    let layer_surface = id(&state.bars[0].layer_surface);
    let requests = fake.requests();
    let layer = requests
        .iter()
        .find(|request| {
            request.object == fake.layer_shell_id() && request.opcode == GET_LAYER_SURFACE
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
    assert_eq!(sent[3], (SET_EXCLUSIVE_ZONE, [0; 4]));
    assert_eq!(sent.len(), 4, "no exclusive edge for a zone of 0");
}

/// With several bars the surface follows the first by order, then name.
#[test]
fn the_surface_follows_the_first_bar_by_order_then_name() {
    let fake = Fake::new();
    let bars = vec![
        bar_on("aaa", Edge::Top).with_order(1),
        bar_on("zzz", Edge::Right).with_order(0),
        bar_on("yyy", Edge::Bottom).with_order(0),
    ];
    let (sent, _) = open(&fake, bars);
    assert_eq!(sent[0], (SET_ANCHOR, [BOTTOM | LEFT | RIGHT, 0, 0, 0]));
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

/// `size = "auto"` and a percentage length are #228: the bar still opens, 30
/// thick and filling its edge, with a warning for each.
#[test]
fn auto_size_and_percentage_length_fall_back_with_a_warning() {
    let fake = Fake::new();
    let logs = cranky_test_utils::capture_logs(|| {
        let bar = bar_on("later", Edge::Top)
            .with_size(BarSize::Auto)
            .with_length(BarLength::Percent(50.0));
        let (sent, _) = open(&fake, vec![bar]);
        assert_eq!(sent[0], (SET_ANCHOR, [TOP | LEFT | RIGHT, 0, 0, 0]));
        assert_eq!(sent[1], (SET_SIZE, [0, 30, 0, 0]));
    });
    assert!(logs.contains("size = \"auto\""), "{logs}");
    assert!(logs.contains("a percentage length"), "{logs}");
}
