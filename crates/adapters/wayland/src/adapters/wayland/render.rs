use super::bar_geometry::BarGeometry;
use super::bar_resize::adopt_geometry;
use super::bar_setup::layer_of;
use super::bar_sizing::{Axis, BarSizing, edge_axis, is_runtime_sized};
use super::focus::monitor_focus;
use super::state::WaylandState;
use super::types::{WaylandBar, WaylandOutputInfo};
use crate::ports::AppReadModel;
use cranky_config::domain::{BarConfig, BarLayer, BarSize, ResolvedBar};
use cranky_events::signals::SignalHub;
use cranky_module_runtime::ports::LayoutSender;
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::{ChildBounds, ModuleId, MonitorId, SizeConstraint};
use std::collections::HashMap;
use tracing::{debug, info_span, warn};
use wayland_client::QueueHandle;

/// Each module's layout bounds, per monitor.
type LayoutsByModule = HashMap<ModuleId, HashMap<MonitorId, ChildBounds>>;

pub(super) fn render_outputs<Snd: LayoutSender>(
    state: &mut WaylandState,
    queue_handle: &QueueHandle<WaylandState>,
    (read_model, layout_senders): (&AppReadModel, &HashMap<ModuleId, Snd>),
) {
    let span = info_span!("render_all_outputs");
    let _enter = span.enter();

    if state.bars.is_empty() {
        log_no_bars();
        return;
    }

    state.paint_bars(queue_handle, read_model);
    let inputs = RenderInputs {
        hub: &state.hub,
        read_model,
        outputs: &state.outputs,
    };
    let all_layouts_by_module = fit_bars(&mut state.bars, &inputs);
    send_layouts(&all_layouts_by_module, layout_senders);
}

/// Brings every bar of `bars` to its config and collects the bounds each root lays out in.
fn fit_bars(bars: &mut [WaylandBar], inputs: &RenderInputs<'_>) -> LayoutsByModule {
    let mut layouts = LayoutsByModule::new();
    for bar in bars {
        let Some(bounds) = fit_bar_to_config(bar, inputs) else {
            continue;
        };
        let output = MonitorId::new(&bar.output_name);
        if let Some(root_id) = inputs.read_model.root_on(&bar.bar_name, &output) {
            layouts.entry(root_id).or_default().insert(output, bounds);
        }
    }
    layouts
}

/// Logs that there is no bar to render.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_no_bars() {
    debug!("No bars available for rendering.");
}

/// Logs that `bar` is skipped until its layer surface is configured.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unconfigured_bar(bar: &WaylandBar) {
    debug!("Skipping render for unconfigured bar: {}", bar.output_name);
}

/// What a render pass reads besides the bar it brings up to date.
struct RenderInputs<'a> {
    hub: &'a SignalHub,
    read_model: &'a AppReadModel,
    outputs: &'a [WaylandOutputInfo],
}

impl RenderInputs<'_> {
    /// What `bar`'s size depends on: the thickness its root measured on its last layout and the
    /// logical size of its output.
    fn sizing_of(&self, bar: &WaylandBar, config: &BarConfig) -> BarSizing {
        let output = self
            .outputs
            .iter()
            .find(|info| info.name == bar.output_name)
            .and_then(|info| info.extent.size(info.scale));
        let output_id = MonitorId::new(&bar.output_name);
        let measured = self
            .read_model
            .root_on(&bar.bar_name, &output_id)
            .and_then(|root| {
                let sizes = self.read_model.module_sizes().get(&output_id)?;
                sizes.get(&root)
            })
            .map(|size| match edge_axis(config.edge()) {
                Axis::Horizontal => size.height(),
                Axis::Vertical => size.width(),
            });
        BarSizing::new(measured, output)
    }
}

/// Brings `bar` to its own config as its output's focus shows it, hot-reloading its geometry and
/// layer when they differ, and returns the bounds its root lays out in; `None`, leaving the bar
/// as is, while it is not configured or the config no longer has it.
fn fit_bar_to_config(bar: &mut WaylandBar, inputs: &RenderInputs<'_>) -> Option<ChildBounds> {
    if !bar.configure.is_configured() {
        log_unconfigured_bar(bar);
        return None;
    }
    let config = inputs.read_model.config().bars().get(&bar.bar_name)?;
    let focus = monitor_focus(inputs.hub, &bar.output_name);
    let resolved = config.resolve(&bar.output_name, focus);
    report_skipped_rules(bar, &resolved);
    let sizing = inputs.sizing_of(bar, resolved.bar());
    let version = bar.geometry.shell_version();
    let geometry = BarGeometry::from_bar_sized(resolved.bar(), version, &sizing);
    let basis = is_runtime_sized(resolved.bar())
        .then(|| BarGeometry::from_bar_sized(resolved.bar(), version, &sizing.unmeasured()));
    adopt_geometry(bar, geometry, basis);
    if bar.layer != resolved.bar().layer() {
        move_bar_to_layer(bar, resolved.bar().layer());
    }
    Some(root_bounds(
        Size::new(bar.width, bar.height),
        resolved.bar(),
    ))
}

/// Logs the rules `resolved` left out of `bar` when they differ from the ones last reported, so
/// a rule that stays skipped is reported once.
fn report_skipped_rules(bar: &mut WaylandBar, resolved: &ResolvedBar) {
    if bar.skipped_rules == resolved.skipped() {
        return;
    }
    bar.skipped_rules = resolved.skipped().to_vec();
    if !bar.skipped_rules.is_empty() {
        log_skipped_rules(bar);
    }
}

/// Logs that rules of `bar` are left out on its output for breaking a cross-key rule.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_skipped_rules(bar: &WaylandBar) {
    let places: Vec<String> = bar
        .skipped_rules
        .iter()
        .map(|index| index.saturating_add(1).to_string())
        .collect();
    warn!(
        "bar \"{}\" on {}: rules {} are skipped, applying them would leave the bar invalid",
        bar.bar_name.as_str(),
        bar.output_name,
        places.join(", ")
    );
}

/// Moves `bar` to `layer`.
fn move_bar_to_layer(bar: &mut WaylandBar, layer: BarLayer) {
    debug!(
        "Moving bar on output {} to layer {layer:?}",
        bar.output_name
    );
    bar.layer = layer;
    bar.move_backdrop_to(layer_of(layer));
    bar.layer_surface.set_layer(layer_of(layer));
    bar.surface.commit();
}

/// The root module's bounds on a bar of `size`: the whole bar, pinned on both axes, except the
/// thickness of an `auto` bar, which the root measures from its content. The measure is read on a
/// later pass and never pins the layout that made it.
const fn root_bounds(size: Size, bar: &BarConfig) -> ChildBounds {
    let bar_rect = Rect::new(Position::new(0, 0), size);
    let (width, height) = (Some(size.width()), Some(size.height()));
    let constraint = match (bar.size(), edge_axis(bar.edge())) {
        (BarSize::Pixels(_), _) => SizeConstraint::new(width, height),
        (BarSize::Auto, Axis::Horizontal) => SizeConstraint::new(width, None),
        (BarSize::Auto, Axis::Vertical) => SizeConstraint::new(None, height),
    };
    ChildBounds::new(bar_rect, constraint)
}

/// Broadcasts root layout bounds to the root module for ALL active monitors.
fn send_layouts<Snd: LayoutSender>(
    layouts: &LayoutsByModule,
    layout_senders: &HashMap<ModuleId, Snd>,
) {
    for (id, sender) in layout_senders {
        if let Some(rects) = layouts.get(id) {
            sender.send_layout(rects.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::render_outputs;
    use crate::adapters::wayland::adapter::{WaylandAdapter, readiness_socket};
    use crate::adapters::wayland::bar_geometry::BarGeometry;
    use crate::adapters::wayland::state::WaylandState;
    use crate::adapters::wayland::tests::fixture::Fake;
    use crate::adapters::wayland::tests::fixture::wire::id;
    use crate::adapters::wayland::types::{ConfigureGate, WaylandBar};
    use crate::ports::AppReadModel;
    use crate::ports::DisplayServerPort;
    use cranky_config::domain::{
        AxisMargins, BarConfig, BarLayer, BarName, BarOverrides, BarRule, BarSize, BarsConfig,
        Config, DismissTrigger, Edge, KeyboardMode, MarginConfig, MarginOffset, MonitorPatterns,
        PopupEmbed,
    };
    use cranky_events::signals::HyprlandState;
    use cranky_events::state::workspaces::MonitorName;
    use cranky_module_runtime::ports::LayoutSender;
    use cranky_primitives::geometry::{Position, Rect, Size};
    use cranky_primitives::{ChildBounds, ModuleId, MonitorFocus, MonitorId, SizeConstraint};
    use std::collections::BTreeMap;
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::Mutex;
    use wayland_client::Proxy;

    /// `zwlr_layer_surface_v1.set_margin`.
    const SET_MARGIN: u16 = 3;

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

    /// Renders one bar on DP-1, configured or not, and returns how many
    /// layouts the root received and how many requests reached the bar's
    /// surfaces.
    fn render_bar(configure: ConfigureGate) -> (usize, usize) {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        let mut bar = fake.bar("DP-1", 1);
        bar.configure = configure;
        let bar_objects = [
            bar.surface.id().protocol_id(),
            bar.layer_surface.id().protocol_id(),
        ];
        state.bars.push(bar);
        let root = ModuleId::new(1);
        let mut read_model = AppReadModel::new(Config::default(), main_root(Some(root)));
        read_model.set_module_ids(vec![root]);
        let senders = HashMap::from([(root, RecordingSender::default())]);
        fake.requests();
        render_outputs(&mut state, &fake.queue_handle, (&read_model, &senders));
        let to_bar = fake
            .requests()
            .iter()
            .filter(|request| bar_objects.contains(&request.object))
            .count();
        let layouts = senders[&root].sent.lock().unwrap().len();
        (layouts, to_bar)
    }

    /// `render_all` sends the bar's resize to the compositor itself: nothing
    /// else flushes the connection before the next event wait.
    /// The roots map of a model whose only bar, `main`, runs `root`.
    fn main_root(
        root: Option<ModuleId>,
    ) -> std::collections::BTreeMap<
        (
            cranky_primitives::BarName,
            cranky_primitives::ContentVariant,
        ),
        ModuleId,
    > {
        root.map(|id| {
            (
                (
                    cranky_primitives::BarName::main(),
                    cranky_primitives::ContentVariant::none(),
                ),
                id,
            )
        })
        .into_iter()
        .collect()
    }

    #[test]
    fn render_all_flushes_the_bar_resize() {
        cranky_test_utils::block_on(async {
            let fake = Fake::new();
            let mut state = fake.state(PopupEmbed::Composite);
            state.bars.push(fake.bar("DP-1", 1));
            let config_rx = state.hub.config_rx();
            let connection = fake.connection().clone();
            let (_notify_tx, notify_rx) = tokio::sync::mpsc::channel(1);
            let mut adapter = WaylandAdapter {
                socket: readiness_socket(&connection).expect("socket"),
                event_queue: connection.new_event_queue(),
                connection,
                state,
                pending_surfaces: Arc::new(Mutex::new(HashMap::new())),
                notify_rx,
                config_rx,
            };
            fake.requests();
            let read_model = AppReadModel::new(Config::default(), main_root(None));
            let senders: HashMap<ModuleId, RecordingSender> = HashMap::new();

            adapter.render_all(&read_model, &senders).expect("rendered");

            assert!(!fake.received().is_empty(), "nothing reached the socket");
        });
    }

    #[test]
    fn unconfigured_bar_is_skipped() {
        assert_eq!(render_bar(ConfigureGate::Pending), (0, 0));
        // The same bar, configured, is resized to the config height and laid out.
        let (layouts, to_bar) = render_bar(ConfigureGate::Configured);
        assert_eq!(layouts, 1);
        assert!(to_bar > 0);
    }

    /// The layouts the root module 1 receives from one render of `state`
    /// with `root` as the read model's root.
    fn root_layouts(
        fake: &Fake,
        state: &mut WaylandState,
        root: Option<ModuleId>,
    ) -> Vec<HashMap<MonitorId, ChildBounds>> {
        let module = ModuleId::new(1);
        let read_model = AppReadModel::new(unfocused_config(), main_root(root));
        let senders = HashMap::from([(module, RecordingSender::default())]);
        render_outputs(state, &fake.queue_handle, (&read_model, &senders));
        senders[&module].sent.lock().unwrap().clone()
    }

    /// How many layouts the root module 1 receives from one render of
    /// `state` with `root` as the read model's root.
    fn layouts_sent(fake: &Fake, state: &mut WaylandState, root: Option<ModuleId>) -> usize {
        root_layouts(fake, state, root).len()
    }

    /// The root's bounds on a `width`×`height` bar: the whole bar, pinned on
    /// both axes.
    const fn full_bar_bounds(width: u32, height: u32) -> ChildBounds {
        let rect = Rect::new(Position::new(0, 0), Size::new(width, height));
        ChildBounds::new(rect, SizeConstraint::new(Some(width), Some(height)))
    }

    /// A configured bar on `name`, `width` wide, its surface 7 high: a height
    /// neither the root's nor its unfocused one.
    fn wide_bar(fake: &Fake, name: &str, width: u32) -> WaylandBar {
        let mut bar = fake.bar(name, 1);
        bar.width = width;
        bar.height = 7;
        bar
    }

    /// A config whose one bar, `main`, is 30 thick, and 20 on a monitor without focus.
    fn unfocused_config() -> Config {
        let overrides = BarOverrides::default().with_size(BarSize::Pixels(20));
        let rule = BarRule::new(None, Some(MonitorFocus::Unfocused), overrides).expect("a rule");
        let bar = BarConfig::default().with_rules(vec![rule]);
        Config::default().with_bars(BarsConfig::new(vec![bar]))
    }

    /// The geometry of a bar `height` thick on the top edge.
    fn geometry_of_height(height: u32) -> BarGeometry {
        BarGeometry::from_bar(&BarConfig::default().with_size(BarSize::Pixels(height)), 5)
    }

    fn focus(state: &WaylandState, monitor: &str) {
        let focused = Some(MonitorName::new(monitor));
        let hyprland = HyprlandState::new(BTreeMap::new(), BTreeMap::new(), focused);
        state.hub.hyprland_tx().send(hyprland).expect("hyprland");
    }

    #[test]
    fn no_bar_sends_no_layout() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        assert_eq!(layouts_sent(&fake, &mut state, Some(ModuleId::new(1))), 0);
    }

    /// The focused monitor's bar takes the root height, any other bar the
    /// unfocused one, and the root lays out at each bar's configured width and
    /// height, whatever the config says.
    #[test]
    fn bar_height_follows_the_monitor_focus() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        state.bars.push(wide_bar(&fake, "DP-1", 800));
        state.bars.push(wide_bar(&fake, "HDMI-A-1", 640));
        focus(&state, "DP-1");
        let layouts = root_layouts(&fake, &mut state, Some(ModuleId::new(1)));
        let geometries: Vec<BarGeometry> = state.bars.iter().map(|bar| bar.geometry).collect();
        assert_eq!(
            geometries,
            vec![geometry_of_height(30), geometry_of_height(20)]
        );
        let expected = HashMap::from([
            (MonitorId::new("DP-1"), full_bar_bounds(800, 7)),
            (MonitorId::new("HDMI-A-1"), full_bar_bounds(640, 7)),
        ]);
        assert_eq!(layouts, vec![expected]);
    }

    /// A margin change alone resizes the bar's layer surface.
    #[test]
    fn margin_change_alone_reloads_the_bar() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        let mut bar = fake.bar("DP-1", 1);
        let offset = MarginOffset::new(3);
        let margins = AxisMargins::new(offset, offset);
        let margined = BarConfig::default().with_margin(MarginConfig::new(margins, margins));
        bar.geometry = BarGeometry::from_bar(&margined, 5);
        let layer_surface = id(&bar.layer_surface);
        state.bars.push(bar);
        fake.requests();
        layouts_sent(&fake, &mut state, Some(ModuleId::new(1)));
        assert_eq!(state.bars[0].geometry, geometry_of_height(30));
        let margins_set: Vec<[u32; 4]> = fake
            .requests()
            .iter()
            .filter(|request| request.object == layer_surface && request.opcode == SET_MARGIN)
            .map(|request| request.args)
            .collect();
        assert_eq!(margins_set, vec![[0; 4]]);
    }

    /// A config whose bar is 30 thick on the left edge.
    fn left_bar_config() -> Config {
        let left = BarConfig::named(BarName::main())
            .with_edge(Edge::Left)
            .with_size(BarSize::Pixels(30));
        Config::default().with_bars(BarsConfig::new(vec![left]))
    }

    /// A config that moves the bar to another edge anchors the layer surface
    /// there on the next render, and a vertical bar lays out at the width and
    /// height its configure gave it.
    #[test]
    fn edge_change_reloads_the_anchors_and_lays_out_at_the_configured_size() {
        const SET_ANCHOR: u16 = 1;
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        let mut bar = wide_bar(&fake, "DP-1", 30);
        bar.height = 600;
        let layer_surface = id(&bar.layer_surface);
        state.bars.push(bar);
        let read_model = AppReadModel::new(left_bar_config(), main_root(Some(ModuleId::new(1))));
        let module = ModuleId::new(1);
        let senders = HashMap::from([(module, RecordingSender::default())]);
        fake.requests();
        render_outputs(&mut state, &fake.queue_handle, (&read_model, &senders));
        let anchors: Vec<u32> = fake
            .requests()
            .iter()
            .filter(|request| request.object == layer_surface && request.opcode == SET_ANCHOR)
            .map(|request| request.args[0])
            .collect();
        let left_edge_and_both_ends = 4 | 1 | 2;
        assert_eq!(anchors, vec![left_edge_and_both_ends]);
        let sent = senders[&module].sent.lock().unwrap().clone();
        let expected = HashMap::from([(MonitorId::new("DP-1"), full_bar_bounds(30, 600))]);
        assert_eq!(sent, vec![expected]);
    }

    /// Without a root module no layout is sent, but the bar is still resized.
    #[test]
    fn without_a_root_module_the_bar_is_resized_but_not_laid_out() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        state.bars.push(fake.bar("DP-1", 1));
        assert_eq!(layouts_sent(&fake, &mut state, None), 0);
        assert_eq!(state.bars[0].geometry, geometry_of_height(30));
    }

    /// A state with a bar `main` 800 wide, `side` 40 wide and `gone` 10 wide on DP-1.
    fn three_bars(fake: &Fake) -> WaylandState {
        let mut state = fake.state(PopupEmbed::Composite);
        for (name, width) in [("main", 800), ("side", 40), ("gone", 10)] {
            let mut bar = wide_bar(fake, "DP-1", width);
            bar.bar_name = BarName::new(name).expect("valid name");
            state.bars.push(bar);
        }
        state
    }

    /// Two bars on one output each send their own layout to their own root, at their own size; a
    /// bar the config no longer has is left alone.
    #[test]
    fn every_bar_lays_out_its_own_root() {
        let fake = Fake::new();
        let mut state = three_bars(&fake);
        let named = |name: &str| BarName::new(name).expect("valid name");
        let bars = BarsConfig::new(vec![
            BarConfig::named(named("main")),
            BarConfig::named(named("side")),
        ]);
        let root = |name: &str, id: u32| {
            let key = (named(name), cranky_primitives::ContentVariant::none());
            (key, ModuleId::new(id))
        };
        let roots = std::collections::BTreeMap::from([root("main", 1), root("side", 2)]);
        let read_model = AppReadModel::new(Config::default().with_bars(bars), roots);
        let senders = HashMap::from([
            (ModuleId::new(1), RecordingSender::default()),
            (ModuleId::new(2), RecordingSender::default()),
        ]);

        render_outputs(&mut state, &fake.queue_handle, (&read_model, &senders));

        let sent = |id: u32| senders[&ModuleId::new(id)].sent.lock().unwrap().clone();
        let on_dp1 = |width| HashMap::from([(MonitorId::new("DP-1"), full_bar_bounds(width, 7))]);
        assert_eq!(sent(1), vec![on_dp1(800)]);
        assert_eq!(sent(2), vec![on_dp1(40)]);
    }

    /// A bar already at the root's height and margin is not resized again.
    #[test]
    fn bar_matching_the_config_is_not_resized_again() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        state.bars.push(fake.bar("DP-1", 1));
        layouts_sent(&fake, &mut state, Some(ModuleId::new(1)));
        let layer_surface = id(&state.bars[0].layer_surface);
        fake.requests();
        assert_eq!(layouts_sent(&fake, &mut state, Some(ModuleId::new(1))), 1);
        let resized = fake
            .requests()
            .iter()
            .any(|request| request.object == layer_surface);
        assert!(!resized);
    }

    /// A rule on `monitors` and `focus` laying `overrides` over the base.
    fn rule(monitors: &[&str], focus: Option<MonitorFocus>, overrides: BarOverrides) -> BarRule {
        let patterns =
            MonitorPatterns::new(monitors.iter().map(|name| (*name).to_string()).collect());
        BarRule::new(patterns, focus, overrides).expect("a rule with a condition")
    }

    /// A config whose one bar, `main`, carries `rules`.
    fn config_with_rules(rules: Vec<BarRule>) -> Config {
        let bar = BarConfig::default().with_rules(rules);
        Config::default().with_bars(BarsConfig::new(vec![bar]))
    }

    /// Renders `state` once against `config`, with `main` rooted at module 1.
    fn render_with(fake: &Fake, state: &mut WaylandState, config: Config) {
        let read_model = AppReadModel::new(config, main_root(Some(ModuleId::new(1))));
        let senders = HashMap::from([(ModuleId::new(1), RecordingSender::default())]);
        render_outputs(state, &fake.queue_handle, (&read_model, &senders));
    }

    /// The thickness of each bar's geometry, in bar order.
    fn geometries(state: &WaylandState) -> Vec<BarGeometry> {
        state.bars.iter().map(|bar| bar.geometry).collect()
    }

    /// Without any focus information every monitor counts as focused, so an unfocused rule never
    /// applies on a guess.
    #[test]
    fn without_focus_information_every_monitor_is_focused() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        state.bars.push(fake.bar("DP-1", 1));
        state.bars.push(fake.bar("HDMI-A-1", 1));

        render_with(&fake, &mut state, unfocused_config());

        assert_eq!(
            geometries(&state),
            vec![geometry_of_height(30), geometry_of_height(30)]
        );
    }

    /// Moving the focus applies the unfocused rule to the monitor that lost it and removes it from
    /// the one that gained it, on the running bars.
    #[test]
    fn moving_the_focus_applies_and_removes_the_rule() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        state.bars.push(wide_bar(&fake, "DP-1", 800));
        state.bars.push(wide_bar(&fake, "HDMI-A-1", 640));

        focus(&state, "DP-1");
        render_with(&fake, &mut state, unfocused_config());
        assert_eq!(
            geometries(&state),
            vec![geometry_of_height(30), geometry_of_height(20)]
        );

        focus(&state, "HDMI-A-1");
        render_with(&fake, &mut state, unfocused_config());
        assert_eq!(
            geometries(&state),
            vec![geometry_of_height(20), geometry_of_height(30)]
        );
    }

    /// A rule on one monitor moves only that monitor's bar to another edge.
    #[test]
    fn a_monitor_rule_moves_only_that_monitors_bar_to_another_edge() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        state.bars.push(fake.bar("eDP-1", 1));
        state.bars.push(fake.bar("DP-2", 1));
        let bottom = BarOverrides::default()
            .with_edge(Edge::Bottom)
            .with_size(BarSize::Pixels(26));

        render_with(
            &fake,
            &mut state,
            config_with_rules(vec![rule(&["eDP-1"], None, bottom)]),
        );

        let bottom_bar = BarConfig::default()
            .with_edge(Edge::Bottom)
            .with_size(BarSize::Pixels(26));
        assert_eq!(
            geometries(&state),
            vec![
                BarGeometry::from_bar(&bottom_bar, 5),
                BarGeometry::from_bar(&BarConfig::default(), 5)
            ]
        );
    }

    /// A rule that changes the layer moves the live surface with `set_layer`, once.
    #[test]
    fn a_rule_that_changes_the_layer_moves_the_live_surface() {
        const SET_LAYER: u16 = 8;
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        let bar = fake.bar("DP-1", 1);
        let layer_surface = id(&bar.layer_surface);
        state.bars.push(bar);
        let overlay = BarOverrides::default().with_layer(BarLayer::Overlay);
        let config = config_with_rules(vec![rule(&["DP-1"], None, overlay)]);
        fake.requests();

        render_with(&fake, &mut state, config.clone());
        render_with(&fake, &mut state, config);

        let moves = fake
            .requests()
            .iter()
            .filter(|request| request.object == layer_surface && request.opcode == SET_LAYER)
            .count();
        assert_eq!((state.bars[0].layer, moves), (BarLayer::Overlay, 1));
    }

    /// A rule that changes the layer moves the backdrop of the bar before the bar.
    #[test]
    fn a_layer_change_moves_the_backdrop_before_the_bar() {
        const SET_LAYER: u16 = 8;
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        let mut bar = fake.bar("DP-1", 1);
        bar.backdrop = Some(fake.backdrop());
        let backdrop = id(bar.backdrop.as_ref().unwrap().layer_surface());
        let layer_surface = id(&bar.layer_surface);
        state.bars.push(bar);
        let overlay = BarOverrides::default().with_layer(BarLayer::Overlay);
        let config = config_with_rules(vec![rule(&["DP-1"], None, overlay)]);
        fake.requests();

        render_with(&fake, &mut state, config);

        let requests = fake.requests();
        let layers: Vec<(u32, u32)> = requests
            .iter()
            .filter(|request| request.opcode == SET_LAYER)
            .map(|request| (request.object, request.args[0]))
            .collect();
        // The bar goes to overlay; its backdrop only to top, which keeps it under every bar.
        assert_eq!(layers, [(backdrop, 2), (layer_surface, 3)]);
    }

    /// A rule that is valid alone and over the whole file but breaks a cross-key rule on one
    /// monitor is left out and reported once, not on every render.
    #[test]
    fn a_rule_that_breaks_a_cross_key_rule_is_skipped_and_reported_once() {
        let fake = Fake::new();
        let mut state = fake.state(PopupEmbed::Composite);
        state.bars.push(fake.bar("eDP-1", 1));
        let on_demand = BarOverrides::default()
            .with_keyboard(KeyboardMode::OnDemand)
            .with_dismiss(vec![]);
        let exclusive = BarOverrides::default().with_keyboard(KeyboardMode::Exclusive);
        let bar = BarConfig::default()
            .with_keyboard(KeyboardMode::Exclusive)
            .with_dismiss(vec![DismissTrigger::Escape])
            .with_rules(vec![
                rule(&["eDP-1"], None, on_demand),
                rule(&[], Some(MonitorFocus::Focused), exclusive),
            ]);
        let config = Config::default().with_bars(BarsConfig::new(vec![bar]));

        let logs = cranky_test_utils::capture_logs(|| {
            render_with(&fake, &mut state, config.clone());
            render_with(&fake, &mut state, config.clone());
        });

        assert_eq!(logs.matches("rules 2 are skipped").count(), 1, "{logs}");
        assert_eq!(state.bars[0].skipped_rules, vec![1]);
    }
}
