//! Bars that size themselves at runtime: an `auto` bar following its content and a percentage bar
//! following its output, the order a resize goes out in, and the bound that stops a loop.

use crate::adapters::wayland::bar_geometry::BarGeometry;
use crate::adapters::wayland::bar_resize::RESIZE_BOUND;
use crate::adapters::wayland::bar_sizing::BarSizing;
use crate::adapters::wayland::render::render_outputs;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::tests::fixture::Fake;
use crate::adapters::wayland::tests::fixture::wire::{Request, id};
use crate::ports::AppReadModel;
use cranky_config::domain::{
    AxisMargins, BarConfig, BarLength, BarName, BarSize, BarsConfig, Config, Edge, MarginConfig,
    MarginOffset, PopupEmbed, Visibility,
};
use cranky_module_runtime::ports::LayoutSender;
use cranky_primitives::geometry::Size;
use cranky_primitives::{ChildBounds, ModuleId, MonitorId};
use std::collections::HashMap;
use std::sync::Mutex;

/// `zwlr_layer_surface_v1.{set_size,set_exclusive_zone}`.
const SET_SIZE: u16 = 0;
const SET_ZONE: u16 = 2;
/// `wl_surface.commit`.
const COMMIT: u16 = 6;

const ROOT: ModuleId = ModuleId::new(1);

/// Records every layout it is sent.
#[derive(Default)]
struct RecordingSender {
    sent: Mutex<Vec<HashMap<MonitorId, ChildBounds>>>,
}

impl LayoutSender for RecordingSender {
    fn send_layout(&self, layout: HashMap<MonitorId, ChildBounds>) {
        self.sent.lock().unwrap().push(layout);
    }
}

fn auto_bar(edge: Edge) -> BarConfig {
    BarConfig::named(BarName::main())
        .with_edge(edge)
        .with_size(BarSize::Auto)
}

/// A state with `bar` open and configured on DP-1, an output 1000×800 logical pixels large.
fn with_bar(fake: &Fake, bar: &BarConfig) -> (WaylandState, Config) {
    let mut state = fake.state(PopupEmbed::Composite);
    let mut info = fake.output_info(7, "DP-1");
    info.extent.set_logical(Size::new(1000, 800));
    state.outputs.push(info);
    let mut open = fake.bar("DP-1", 1);
    let sizing = BarSizing::new(None, Some(Size::new(1000, 800)));
    open.geometry = BarGeometry::from_bar_sized(bar, 5, &sizing);
    state.bars.push(open);
    let config = Config::default().with_bars(BarsConfig::new(vec![bar.clone()]));
    (state, config)
}

/// One render pass of `state`, the root having measured `measured`; the layouts the root got.
fn pass(
    fake: &Fake,
    (state, config): (&mut WaylandState, &Config),
    measured: Option<Size>,
) -> Vec<HashMap<MonitorId, ChildBounds>> {
    let roots = std::collections::BTreeMap::from([(
        (BarName::main(), cranky_primitives::ContentVariant::none()),
        ROOT,
    )]);
    let mut read_model = AppReadModel::new(config.clone(), roots);
    read_model.set_module_ids(vec![ROOT]);
    if let Some(size) = measured {
        let sizes = HashMap::from([(MonitorId::new("DP-1"), HashMap::from([(ROOT, size)]))]);
        read_model.set_module_sizes(sizes);
    }
    let senders = HashMap::from([(ROOT, RecordingSender::default())]);
    render_outputs(state, &fake.queue_handle, (&read_model, &senders));
    senders[&ROOT].sent.lock().unwrap().clone()
}

fn sent_to(requests: &[Request], object: u32, opcode: u16) -> Vec<Request> {
    requests
        .iter()
        .filter(|request| request.object == object && request.opcode == opcode)
        .copied()
        .collect()
}

/// What the content measures on a bar `thickness` thick: it grows at 40, and shrinks otherwise.
const fn answer(thickness: u32) -> u32 {
    if thickness == 40 { 60 } else { 40 }
}

/// An `auto` bar takes the thickness its root measured, and the size, the zone and one commit
/// go out together, in that order.
#[test]
fn an_auto_bar_follows_the_thickness_its_content_measured() {
    let fake = Fake::new();
    let bar = auto_bar(Edge::Top);
    let (mut state, config) = with_bar(&fake, &bar);
    let (layer_surface, surface) = (id(&state.bars[0].layer_surface), id(&state.bars[0].surface));
    fake.requests();
    pass(&fake, (&mut state, &config), Some(Size::new(1000, 48)));
    let requests = fake.requests();
    let to_bar: Vec<(u32, u16)> = requests
        .iter()
        .filter(|request| request.object == layer_surface || request.object == surface)
        .map(|request| (request.object, request.opcode))
        .collect();
    let position = |object, opcode| to_bar.iter().position(|sent| *sent == (object, opcode));
    assert_eq!(
        sent_to(&requests, layer_surface, SET_SIZE)[0].args,
        [0, 48, 0, 0]
    );
    assert_eq!(sent_to(&requests, layer_surface, SET_ZONE)[0].args[0], 48);
    assert!(position(layer_surface, SET_SIZE) < position(layer_surface, SET_ZONE));
    assert!(position(layer_surface, SET_ZONE) < position(surface, COMMIT));
    assert_eq!(sent_to(&requests, surface, COMMIT).len(), 1);
    pass(&fake, (&mut state, &config), Some(Size::new(1000, 20)));
    assert_eq!(state.bars[0].geometry.requested_size(), Size::new(0, 20));
}

/// The new buffer is attached only after the compositor's configure: until then the bar keeps its
/// size and buffer, and the configure takes the pending size away.
#[test]
fn the_buffer_follows_the_configure_not_the_request() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, config) = with_bar(&fake, &auto_bar(Edge::Top));
        pass(&fake, (&mut state, &config), Some(Size::new(1000, 48)));
        let bar = &state.bars[0];
        assert_eq!((bar.width, bar.height), (1, 1));
        assert_eq!(bar.shm_buffer.height(), 1);
        assert_eq!(bar.pending_resize, Some(Size::new(0, 48)));
        fake.configure_bar(&mut state, Size::new(1000, 48));
        let bar = &state.bars[0];
        assert_eq!(
            (bar.shm_buffer.width(), bar.shm_buffer.height()),
            (1000, 48)
        );
        assert_eq!(bar.pending_resize, None);
    });
}

/// A resize that arrives while one is pending replaces it.
#[test]
fn a_newer_resize_replaces_the_pending_one() {
    let fake = Fake::new();
    let (mut state, config) = with_bar(&fake, &auto_bar(Edge::Top));
    pass(&fake, (&mut state, &config), Some(Size::new(1000, 48)));
    pass(&fake, (&mut state, &config), Some(Size::new(1000, 64)));
    assert_eq!(state.bars[0].pending_resize, Some(Size::new(0, 64)));
}

/// The root of an `auto` bar is not pinned on the axis it measures, but is on the other one.
#[test]
fn the_root_of_an_auto_bar_measures_its_thickness_unconstrained() {
    let fake = Fake::new();
    let (mut state, config) = with_bar(&fake, &auto_bar(Edge::Top));
    let top = pass(&fake, (&mut state, &config), None);
    let constraint = top[0][&MonitorId::new("DP-1")].constraint();
    assert_eq!((constraint.width(), constraint.height()), (Some(1), None));
    let (mut state, config) = with_bar(&fake, &auto_bar(Edge::Left));
    let left = pass(&fake, (&mut state, &config), None);
    let constraint = left[0][&MonitorId::new("DP-1")].constraint();
    assert_eq!((constraint.width(), constraint.height()), (None, Some(1)));
}

/// Content whose size oscillates stops resizing the bar at the bound, which then keeps its last
/// size and warns once.
#[test]
fn oscillating_content_stops_resizing_at_the_bound() {
    let fake = Fake::new();
    let (mut state, config) = with_bar(&fake, &auto_bar(Edge::Top));
    let layer_surface = id(&state.bars[0].layer_surface);
    fake.requests();
    let logs = cranky_test_utils::capture_logs(|| {
        for _ in 0..20 {
            // Content whose size answers the bar's: 40 thick it grows, otherwise it shrinks.
            let thickness = state.bars[0].geometry.requested_size().height();
            let height = answer(thickness);
            pass(&fake, (&mut state, &config), Some(Size::new(1000, height)));
        }
    });
    let resizes = sent_to(&fake.requests(), layer_surface, SET_SIZE).len();
    assert_eq!(resizes, usize::try_from(RESIZE_BOUND).unwrap());
    assert_eq!(state.bars[0].geometry.requested_size(), Size::new(0, 60));
    assert_eq!(logs.matches("times in a row").count(), 1, "{logs}");
    assert!(
        logs.contains("resized 8 times in a row: keeping 1x1"),
        "{logs}"
    );
}

/// A pass that leaves the size alone starts the count again, so content that settles between
/// changes is never cut off.
#[test]
fn a_settled_pass_gives_the_bar_its_budget_back() {
    let fake = Fake::new();
    let (mut state, config) = with_bar(&fake, &auto_bar(Edge::Top));
    let layer_surface = id(&state.bars[0].layer_surface);
    fake.requests();
    for round in 0..20 {
        let height = 40 + 10 * (round / 2 % 2);
        pass(&fake, (&mut state, &config), Some(Size::new(1000, height)));
    }
    assert_eq!(sent_to(&fake.requests(), layer_surface, SET_SIZE).len(), 10);
}

/// A hidden bar is left alone, and takes its measure when it is shown.
#[test]
fn a_hidden_bar_is_measured_when_it_is_shown() {
    let fake = Fake::new();
    let (mut state, config) = with_bar(&fake, &auto_bar(Edge::Top));
    let layer_surface = id(&state.bars[0].layer_surface);
    state.bars[0].visibility = Visibility::Hidden;
    fake.requests();
    pass(&fake, (&mut state, &config), Some(Size::new(1000, 48)));
    assert_eq!(sent_to(&fake.requests(), layer_surface, SET_SIZE).len(), 0);
    assert_eq!(state.bars[0].geometry.requested_size(), Size::new(0, 30));
    state.bars[0].visibility = Visibility::Shown;
    pass(&fake, (&mut state, &config), Some(Size::new(1000, 48)));
    assert_eq!(state.bars[0].geometry.requested_size(), Size::new(0, 48));
}

/// A percentage length follows the output: its logical size, and its mode and scale until there
/// is one.
#[test]
fn a_percentage_length_follows_its_output() {
    let fake = Fake::new();
    let bar = BarConfig::named(BarName::main()).with_length(BarLength::Percent(50.0));
    let (mut state, config) = with_bar(&fake, &bar);
    pass(&fake, (&mut state, &config), None);
    assert_eq!(state.bars[0].geometry.requested_size(), Size::new(500, 30));
    state.outputs[0].extent.set_logical(Size::new(2000, 800));
    pass(&fake, (&mut state, &config), None);
    assert_eq!(state.bars[0].geometry.requested_size(), Size::new(1000, 30));
}

/// Without a logical size the mode divided by the scale sizes the output, and a scale change
/// moves the bar.
#[test]
fn a_percentage_length_follows_a_mode_and_scale_change() {
    let fake = Fake::new();
    let bar = BarConfig::named(BarName::main()).with_length(BarLength::Percent(50.0));
    let (mut state, config) = with_bar(&fake, &bar);
    state.outputs[0].extent = crate::adapters::wayland::types::OutputExtent::default();
    state.outputs[0].extent.set_mode(Size::new(3840, 2160));
    pass(&fake, (&mut state, &config), None);
    assert_eq!(state.bars[0].geometry.requested_size(), Size::new(1920, 30));
    state.outputs[0].scale = 2;
    pass(&fake, (&mut state, &config), None);
    assert_eq!(state.bars[0].geometry.requested_size(), Size::new(960, 30));
}

/// Runs content that answers the bar's size with another until the bound trips, and checks that
/// the bar is held at 60 thick, past the bound.
fn trip(fake: &Fake, (state, config): (&mut WaylandState, &Config)) {
    for _ in 0..20 {
        let thickness = state.bars[0].geometry.requested_size().height();
        pass(
            fake,
            (state, config),
            Some(Size::new(1000, answer(thickness))),
        );
    }
    assert_eq!(state.bars[0].geometry.requested_size().height(), 60);
}

/// A config edit after the bound tripped is applied at once, not held until the content settles.
#[test]
fn a_config_edit_after_the_bound_is_applied_at_once() {
    let fake = Fake::new();
    let bar = auto_bar(Edge::Top);
    let (mut state, config) = with_bar(&fake, &bar);
    trip(&fake, (&mut state, &config));
    let margin = MarginOffset::new(5);
    let axes = AxisMargins::new(margin, margin);
    let edited = bar.with_margin(MarginConfig::new(axes, axes));
    let edited_config = Config::default().with_bars(BarsConfig::new(vec![edited]));
    pass(
        &fake,
        (&mut state, &edited_config),
        Some(Size::new(1000, 40)),
    );
    assert_eq!(state.bars[0].geometry.rest_margin(), [5; 4]);
    assert_eq!(state.bars[0].geometry.requested_size().height(), 40);
}

/// A change of the output's size or scale after the bound tripped is applied at once.
#[test]
fn an_output_change_after_the_bound_is_applied_at_once() {
    let fake = Fake::new();
    let bar = auto_bar(Edge::Top).with_length(BarLength::Percent(50.0));
    let (mut state, config) = with_bar(&fake, &bar);
    trip(&fake, (&mut state, &config));
    assert_eq!(state.bars[0].geometry.requested_size().width(), 500);
    state.outputs[0].extent.set_logical(Size::new(2000, 800));
    pass(&fake, (&mut state, &config), Some(Size::new(1000, 40)));
    assert_eq!(state.bars[0].geometry.requested_size(), Size::new(1000, 40));
}

/// Showing a hidden bar after the bound tripped measures it afresh and applies the size at once.
#[test]
fn showing_a_bar_after_the_bound_applies_its_size_at_once() {
    let fake = Fake::new();
    let (mut state, config) = with_bar(&fake, &auto_bar(Edge::Top));
    trip(&fake, (&mut state, &config));
    state.bars[0].visibility = Visibility::Hidden;
    pass(&fake, (&mut state, &config), Some(Size::new(1000, 40)));
    state.bars[0].visibility = Visibility::Shown;
    pass(&fake, (&mut state, &config), Some(Size::new(1000, 40)));
    assert_eq!(state.bars[0].geometry.requested_size().height(), 40);
}
