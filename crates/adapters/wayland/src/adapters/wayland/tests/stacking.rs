//! What puts every backdrop under every bar of an output: the backdrops are requested first, they
//! are on `top` for a bar on `top` or `overlay`, and an output that gets a new bar opens all its
//! bars again in that order.

use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::tests::fixture::Fake;
use crate::adapters::wayland::tests::fixture::wire::{Request, id};
use cranky_config::domain::{
    BarConfig, BarLayer, BarName, BarSize, BarsConfig, Config, DismissTrigger, Edge, PopupEmbed,
};

/// `zwlr_layer_shell_v1.get_layer_surface` and `zwlr_layer_surface_v1.destroy`.
const GET_LAYER_SURFACE: u16 = 0;
const LAYER_SURFACE_DESTROY: u16 = 7;
/// `zwlr_layer_shell_v1.layer`.
const BACKGROUND: u32 = 0;
const BOTTOM: u32 = 1;
const TOP: u32 = 2;
const OVERLAY: u32 = 3;

fn bar(name: &str, layer: BarLayer, dismiss: Vec<DismissTrigger>) -> BarConfig {
    let name = BarName::new(name).expect("valid name");
    BarConfig::named(name)
        .with_edge(Edge::Top)
        .with_size(BarSize::Pixels(30))
        .with_layer(layer)
        .with_dismiss(dismiss)
}

fn state_with(fake: &Fake, outputs: &[(u32, &str)], bars: Vec<BarConfig>) -> WaylandState {
    let mut state = fake.state(PopupEmbed::Composite);
    for (global, name) in outputs {
        state.outputs.push(fake.output_info(*global, name));
    }
    set_bars(&state, bars);
    state
}

fn set_bars(state: &WaylandState, bars: Vec<BarConfig>) {
    let config = Config::default().with_bars(BarsConfig::new(bars));
    state.hub.config_tx().send(config).expect("config");
}

/// The `(layer surface id, layer)` of every layer surface asked for, in request order.
fn layer_requests(fake: &Fake) -> Vec<(u32, u32)> {
    let shell = fake.layer_shell_id();
    let requests = fake.requests();
    layers_in(&requests, shell)
}

fn layers_in(requests: &[Request], shell: u32) -> Vec<(u32, u32)> {
    requests
        .iter()
        .filter(|request| request.object == shell && request.opcode == GET_LAYER_SURFACE)
        .map(|request| (request.arg, request.args[3]))
        .collect()
}

fn bar_ids(state: &WaylandState) -> Vec<u32> {
    state
        .bars
        .iter()
        .map(|bar| id(&bar.layer_surface))
        .collect()
}

/// Whether `requested` starts with as many layer surfaces that are none of `bars` as there are
/// bars, and ends with the bars.
fn backdrops_then_bars(requested: &[u32], bars: &[u32]) -> bool {
    let (backdrops, rest) = requested.split_at(bars.len());
    backdrops.iter().all(|layer| !bars.contains(layer)) && rest == bars
}

/// On every output the layer surfaces of all the backdrops are requested before any bar's, and a
/// bar that lists nothing has its backdrop too.
#[test]
fn every_backdrop_of_an_output_is_requested_before_any_bar() {
    let fake = Fake::new();
    let bars = vec![
        bar("aaa", BarLayer::Top, vec![DismissTrigger::ClickOutside]),
        bar("bbb", BarLayer::Top, Vec::new()),
        bar("ccc", BarLayer::Overlay, vec![DismissTrigger::ClickOutside]),
    ];
    let mut state = state_with(&fake, &[(7, "DP-1"), (8, "DP-2")], bars);
    fake.requests();

    state.create_bars(&fake.queue_handle).expect("bars");

    let requested: Vec<u32> = layer_requests(&fake)
        .iter()
        .map(|(layer, _)| *layer)
        .collect();
    let bars = bar_ids(&state);
    assert_eq!(requested.len(), 12);
    assert!(
        backdrops_then_bars(&requested[..6], &bars[..3]),
        "{requested:?}"
    );
    assert!(
        backdrops_then_bars(&requested[6..], &bars[3..]),
        "{requested:?}"
    );
}

/// The layer a backdrop was asked for, for a bar on `layer`, next to the layer the bar got.
fn layers_of_backdrop_and_bar(fake: &Fake, layer: BarLayer) -> (Option<u32>, Option<u32>) {
    let mut state = state_with(fake, &[(7, "DP-1")], vec![bar("one", layer, Vec::new())]);
    fake.requests();
    state.create_bars(&fake.queue_handle).expect("bar");
    let asked = layer_requests(fake);
    let bar_surface = id(&state.bars[0].layer_surface);
    let layer_of = |is_bar: bool| {
        let found = asked
            .iter()
            .find(|(surface, _)| (*surface == bar_surface) == is_bar);
        found.map(|(_, got)| *got)
    };
    (layer_of(false), layer_of(true))
}

/// A backdrop is on `top` for a bar on `top` or `overlay` and on the bar's own layer otherwise.
#[test]
fn a_backdrop_is_on_top_for_top_and_overlay_bars_and_on_the_bar_layer_otherwise() {
    let fake = Fake::new();
    let cases = [
        (BarLayer::Background, BACKGROUND, BACKGROUND),
        (BarLayer::Bottom, BOTTOM, BOTTOM),
        (BarLayer::Top, TOP, TOP),
        (BarLayer::Overlay, TOP, OVERLAY),
    ];
    for (layer, backdrop, own) in cases {
        let layers = layers_of_backdrop_and_bar(&fake, layer);
        assert_eq!(layers, (Some(backdrop), Some(own)), "a bar on {layer:?}");
    }
}

/// An output that has a bar and gets another opens all its bars again, backdrops first, and the
/// old surfaces are destroyed.
#[test]
fn a_bar_added_to_an_output_with_bars_opens_them_all_again_in_order() {
    let fake = Fake::new();
    let one = bar("aaa", BarLayer::Top, vec![DismissTrigger::ClickOutside]);
    let mut state = state_with(&fake, &[(7, "DP-1")], vec![one.clone()]);
    state.create_bars(&fake.queue_handle).expect("first bar");
    let old_bar = id(&state.bars[0].layer_surface);
    set_bars(&state, vec![one, bar("bbb", BarLayer::Top, Vec::new())]);
    fake.requests();

    state.create_bars(&fake.queue_handle).expect("both bars");

    let requests = fake.requests();
    assert!(
        was_destroyed(&requests, old_bar),
        "the first bar was destroyed"
    );
    let layers = layers_in(&requests, fake.layer_shell_id());
    let requested: Vec<u32> = layers.iter().map(|(layer, _)| *layer).collect();
    assert_eq!(requested.len(), 4);
    assert!(
        backdrops_then_bars(&requested, &bar_ids(&state)),
        "{requested:?}"
    );
}

fn was_destroyed(requests: &[Request], layer_surface: u32) -> bool {
    requests
        .iter()
        .any(|request| request.opcode == LAYER_SURFACE_DESTROY && request.object == layer_surface)
}

/// An output with no bar yet that appears later is opened like at start, without destroying what
/// the other outputs have.
#[test]
fn a_later_output_leaves_the_bars_of_the_other_outputs_alone() {
    let fake = Fake::new();
    let mut state = state_with(
        &fake,
        &[(7, "DP-1")],
        vec![bar("aaa", BarLayer::Top, Vec::new())],
    );
    state.create_bars(&fake.queue_handle).expect("first output");
    let first = id(&state.bars[0].layer_surface);
    state.outputs.push(fake.output_info(8, "DP-2"));
    fake.requests();

    state
        .create_bars(&fake.queue_handle)
        .expect("second output");

    let destroyed = fake
        .requests()
        .iter()
        .any(|request| request.opcode == LAYER_SURFACE_DESTROY && request.object == first);
    assert!(!destroyed);
    assert_eq!(state.bars.len(), 2);
}
