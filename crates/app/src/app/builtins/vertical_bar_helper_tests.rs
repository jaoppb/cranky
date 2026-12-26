//! Helpers that render a built-in module inside a bar of a given edge, in Lua and in Rhai, so the
//! tree tests of every module share one way of placing it in a vertical bar.

use super::tests::{find_builtin, get_test_env};
use cranky_config::domain::{Config, EngineId, EngineSelection, ModuleConfig, Remarks, Wording};
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext, RenderContext};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::geometry::Position;
use cranky_primitives::{
    BarName, Edge, ModuleName, ModuleOptions, MonitorFocus, MonitorId, Orientation, SizeConstraint,
};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::layout_engine::domain::{LayoutRoot, RenderNode};
use cranky_render::layout_engine::ports::LayoutEnginePort;
use cranky_render::styling::adapters::fs_loader::CompositeStyleResolver;
use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
use cranky_render::styling::domain::StyleSheetName;
use cranky_render::styling::ports::CssParserPort;
use cranky_render::vdom::domain::styling_bridge::StylePass;
use cranky_render::vdom::domain::{InteractedNodes, InteractionContext, VNode};

/// The bar named `side` on `edge`, 40px thick; `edge` must be the left or the right one.
pub(super) fn vertical_bar(edge: Edge) -> BarView {
    let bar = BarView::new(BarName::new("side").unwrap(), edge, 40);
    assert_eq!(bar.orientation(), Orientation::Vertical, "{edge:?}");
    bar
}

/// The built-in `name` of `engine`, initialised with `options` as a module of `bar`.
pub(super) fn init_in_bar(
    (name, engine): (&str, &str),
    options: ModuleOptions,
    bar: &BarView,
) -> Box<dyn AnyModulePort> {
    let env = get_test_env();
    let mut module = find_builtin(&env, name, engine);
    let config = ModuleConfig::new(ModuleName::new(name), options)
        .with_engine(EngineSelection::Explicit(EngineId::new(engine)));
    module
        .init(&config, &InitContext::new(&Config::default(), bar))
        .unwrap();
    module
}

/// The built-in `name` of `engine` in the main bar, under a configuration with `remarks`.
pub(super) fn init_worded(
    (name, engine): (&str, &str),
    remarks: Remarks,
) -> Box<dyn AnyModulePort> {
    let env = get_test_env();
    let mut module = find_builtin(&env, name, engine);
    let config = ModuleConfig::new(ModuleName::new(name), ModuleOptions::default())
        .with_engine(EngineSelection::Explicit(EngineId::new(engine)));
    let wording = Wording::default().with_remarks(remarks);
    module
        .init_in_main_bar(&config, &Config::default().with_wording(wording))
        .unwrap();
    module
}

/// What `module` renders on `DP-1` as a module of `bar`.
pub(super) fn render_in_bar(module: &dyn AnyModulePort, bar: &BarView) -> VNode {
    let monitor = MonitorId::new("DP-1");
    module.render(&RenderContext::new(&monitor, bar))
}

/// What the built-in `name` of `engine` renders on `DP-1` inside a vertical bar on `edge`, with
/// no options and no signal.
pub(super) fn render_in_vertical_bar((name, engine): (&str, &str), edge: Edge) -> VNode {
    let bar = vertical_bar(edge);
    let module = init_in_bar((name, engine), ModuleOptions::default(), &bar);
    render_in_bar(module.as_ref(), &bar)
}

/// The style resolver of the shipped `bar.css`.
fn bar_style_resolver() -> CompositeStyleResolver {
    let css = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/styles/bar.css"
    ));
    let sheet = LightningCssAdapter::new()
        .parse_stylesheet(StyleSheetName::new("bar").unwrap(), css)
        .unwrap();
    CompositeStyleResolver::new(vec![sheet])
}

/// A text measurer that gives every character 7px and every line 16px.
struct Glyphs;

impl cranky_canvas::ports::text::TextMeasurer for Glyphs {
    fn measure(
        &mut self,
        text: &str,
        _font: cranky_canvas::ports::text::TextFont<'_>,
    ) -> cranky_primitives::geometry::Size {
        let width = u32::try_from(text.chars().count()).unwrap_or(0);
        cranky_primitives::geometry::Size::new(width.saturating_mul(7), 16)
    }
}

/// `tree`, a bar root, styled by the shipped `bar.css` as one on `edge` and laid out in a host of
/// `width` by `height`.
pub(super) fn lay_out_bar(tree: &VNode, edge: Edge, (width, height): (u32, u32)) -> RenderNode {
    let resolver = bar_style_resolver();
    let nodes = InteractedNodes::new(None, None, None);
    let context = InteractionContext::new(nodes, MonitorFocus::Focused).with_bar_edge(edge);
    let main = cranky_primitives::BarVariant::of_bar(BarName::main());
    let pass = StylePass::new(&resolver, &main).with_interaction(Some(&context));
    let root = LayoutRoot::new(
        tree.resolve_styles(&pass),
        Position::new(0, 0),
        SizeConstraint::new(Some(width), Some(height)),
    );
    TaffyLayoutAdapter::new()
        .calculate_layout(root, &mut Glyphs)
        .unwrap()
}
