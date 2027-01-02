//! A vertical bar pins the width of the status modules, and their blocks must take all of it: the
//! golden images are drawn at the content's width, so they cannot show it.

use super::vertical_bar_helper_tests::{init_in_bar, render_in_bar};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::state::battery::{BatteryReading, BatteryState, ChargeState};
use cranky_events::state::metrics::{CpuUsage, MetricsState};
use cranky_events::state::mpris::{MprisState, PlayerName, PlayerState};
use cranky_module_runtime::ports::BarView;
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::{BarName, Edge, ModuleOptions, MonitorFocus, SizeConstraint};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::layout_engine::domain::{LayoutRoot, RenderNode};
use cranky_render::layout_engine::ports::LayoutEnginePort;
use cranky_render::styling::adapters::fs_loader::CompositeStyleResolver;
use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
use cranky_render::styling::domain::StyleSheetName;
use cranky_render::styling::ports::CssParserPort;
use cranky_render::vdom::domain::styling_bridge::StylePass;
use cranky_render::vdom::domain::{InteractedNodes, InteractionContext, VNode};
use std::collections::HashMap;

/// The widths a vertical bar of the design and of the default configuration pin.
const WIDTHS: [u32; 2] = [44, 40];

/// A text measurer that gives every character 7px and every line 14px.
struct Glyphs;

impl cranky_canvas::ports::text::TextMeasurer for Glyphs {
    fn measure(&mut self, text: &str, _font: cranky_canvas::ports::text::TextFont<'_>) -> Size {
        let width = u32::try_from(text.chars().count()).unwrap_or(0);
        Size::new(width.saturating_mul(7), 14)
    }
}

/// The module `name` of `engine` in a left bar `width` thick, over `hub`, laid out with its own
/// sheets and pinned to that width.
fn pinned((name, engine): (&str, &str), hub: &SignalHub, width: u32) -> RenderNode {
    let bar = BarView::new(BarName::new("side").unwrap(), Edge::Left, width);
    let mut module = init_in_bar((name, engine), ModuleOptions::default(), &bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    let tree = render_in_bar(module.as_ref(), &bar);
    let styles = module.style_sheets();
    let names = std::iter::once("base").chain(styles.iter().map(StyleSheetName::as_str));
    lay_out(&tree, names, width)
}

/// `tree` styled by the built-in sheets `names` and laid out in a left bar `width` thick.
fn lay_out<'a>(tree: &VNode, names: impl Iterator<Item = &'a str>, width: u32) -> RenderNode {
    let parser = LightningCssAdapter::new();
    let sheets = names
        .map(|name| {
            let css = cranky_embedded::styles::source(name).expect("a built-in sheet");
            parser
                .parse_stylesheet(StyleSheetName::new(name).unwrap(), css)
                .unwrap()
        })
        .collect();
    let resolver = CompositeStyleResolver::new(sheets);
    let nodes = InteractedNodes::new(None, None, None);
    let context = InteractionContext::new(nodes, MonitorFocus::Focused).with_bar_edge(Edge::Left);
    let main = cranky_primitives::BarVariant::of_bar(BarName::main());
    let pass = StylePass::new(&resolver, &main).with_interaction(Some(&context));
    let root = LayoutRoot::new(
        tree.resolve_styles(&pass),
        Position::new(0, 0),
        SizeConstraint::new(Some(width), None),
    );
    TaffyLayoutAdapter::new()
        .calculate_layout(root, &mut Glyphs)
        .unwrap()
}

fn width_of(node: &RenderNode) -> u32 {
    node.rect().size().width()
}

fn first_child(node: &RenderNode) -> &RenderNode {
    node.children().first().expect("a child")
}

fn hub() -> SignalHub {
    SignalHub::new(Config::default())
}

/// A hub whose CPU is at a critical level.
fn hot_cpu() -> SignalHub {
    let hub = hub();
    let config = hub.config_rx().borrow().metrics().clone();
    let state = MetricsState::default()
        .with_cpu_usage(CpuUsage::new(95.0))
        .with_config(config);
    hub.metrics_tx().send(state).unwrap();
    hub
}

fn flat_battery() -> SignalHub {
    let hub = hub();
    let reading = BatteryReading::new(5.0, ChargeState::Discharging);
    hub.battery_tx()
        .send(BatteryState::new(reading, Vec::new()))
        .unwrap();
    hub
}

fn one_player() -> SignalHub {
    let hub = hub();
    let player = PlayerState::new(PlayerName::new("Tunes"));
    let players = HashMap::from([("org.tunes".to_string(), player)]);
    hub.mpris_tx().send(MprisState::new(None, players)).unwrap();
    hub
}

#[test]
fn test_the_critical_blocks_and_the_play_button_fill_a_pinned_vertical_bar_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        for width in WIDTHS {
            let reading = pinned(("metrics", engine), &hot_cpu(), width);
            assert_eq!(width_of(first_child(&reading)), width, "metrics {engine}");
            let battery = pinned(("battery", engine), &flat_battery(), width);
            assert_eq!(width_of(&battery), width, "battery {engine}");
            let player = pinned(("mpris", engine), &one_player(), width);
            assert_eq!(width_of(first_child(&player)), width, "mpris {engine}");
        }
    }
}
