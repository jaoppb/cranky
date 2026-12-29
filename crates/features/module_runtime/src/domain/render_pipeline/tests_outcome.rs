//! What a render hands to code outside this crate: the painted buffer, the open popup's tree and
//! the paint of floating content.
use super::paint_floating;
use super::pipeline::RenderPipeline;
use crate::test_support::{MockCanvasFactory, PipelineFixture, TestModulePort, process_monitor};
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::{Position, Rect, Scale, Size};
use cranky_primitives::{ModuleName, ModuleOptions, MonitorFocus, SizeConstraint};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::layout_engine::domain::{NodePath, RenderNode, SurfaceSpace};
use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
use cranky_render::styling::domain::ComputedStyle;
use cranky_render::styling::domain::{ElementQuery, InheritedStyle, StyleSheetName};
use cranky_render::styling::ports::{CssParserPort, ParsedStyleSheetPort, StyleResolverPort};
use cranky_render::vdom::domain::styling_bridge::TreeRole;
use cranky_render::vdom::domain::{
    ElementSelectors, InteractedNodes, InteractionContext, Interactions, ModuleParams, NodeRef,
    PopupSpec, TextContent, VNode,
};

fn text(content: &str) -> VNode {
    VNode::new_text(
        TextContent::new(content.to_string()),
        ElementSelectors::default(),
        Interactions::default(),
    )
}

/// A laid-out rect of `size` at (3, 4).
fn laid_out(size: Size) -> RenderNode {
    RenderNode::Rect {
        path: NodePath::root_in(SurfaceSpace::Popup),
        node_key: None,
        rect: Rect::new(Position::new(3, 4), size),
        style: ComputedStyle::default(),
        on_click: None,
        on_hover: None,
        tooltip: None,
        popup: None,
        panel: None,
    }
}

#[test]
fn a_painted_module_exposes_a_buffer_of_the_size_of_its_bounds() {
    let mut pipeline = RenderPipeline::new();
    let mut fixture = PipelineFixture::<TaffyLayoutAdapter>::default();
    let mon = MonitorId::new("DP-1");
    let port = TestModulePort::new(text("a"));
    let mut ctx = fixture.ctx(&mon);
    ctx.current_bounds = Some(Rect::new(Position::new(5, 6), Size::new(30, 20)));

    let outcome = process_monitor(&mut pipeline, &port, ctx).expect("rendered");

    let (buffer, position) = outcome.buffer().expect("painted");
    assert_eq!(*buffer.size(), Size::new(30, 20));
    assert_eq!(*position, Position::new(5, 6));
}

#[test]
fn an_open_popup_exposes_its_laid_out_tree() {
    let mut pipeline = RenderPipeline::new();
    let mut fixture = PipelineFixture::<TaffyLayoutAdapter>::default();
    let mon = MonitorId::new("DP-1");
    let port = TestModulePort::new(text("a").with_popup(PopupSpec::new(Box::new(text("inside")))));

    let outcome = process_monitor(&mut pipeline, &port, fixture.ctx(&mon)).expect("rendered");

    let popup = outcome.popup_layout().expect("an open popup");
    assert!(matches!(popup.node(), RenderNode::Text { text, .. } if text.as_str() == "inside"));
}

#[test]
fn floating_content_is_painted_at_its_size_times_the_scale() {
    let mut factory = MockCanvasFactory;
    let node = laid_out(Size::new(10, 7));

    let (buffer, _) = paint_floating(&node, &mut factory, Scale::new(2.0)).expect("painted");

    assert_eq!(*buffer.size(), Size::new(20, 14));
}

#[test]
fn floating_content_with_no_area_is_not_painted() {
    let mut factory = MockCanvasFactory;
    let node = laid_out(Size::new(0, 7));

    assert!(paint_floating(&node, &mut factory, Scale::new(1.0)).is_none());
}

#[test]
fn a_hovered_node_exposes_its_laid_out_tooltip() {
    let mut pipeline = RenderPipeline::new();
    let mut fixture = PipelineFixture::<TaffyLayoutAdapter>::default();
    let mon = MonitorId::new("DP-1");
    let port = TestModulePort::new(text("a").with_tooltip(Box::new(text("tip"))));
    let root = NodeRef::new(Vec::new(), NodePath::root_in(SurfaceSpace::Bar));
    let nodes = InteractedNodes::new(Some(root), None, None);
    let mut ctx = fixture.ctx(&mon);
    ctx.interaction_context = Some(InteractionContext::new(nodes, MonitorFocus::Focused));

    let outcome = process_monitor(&mut pipeline, &port, ctx).expect("rendered");

    let tooltip = outcome.tooltip_layout().expect("a tooltip");
    assert!(matches!(tooltip, RenderNode::Text { text, .. } if text.as_str() == "tip"));
}

#[test]
fn an_embedded_module_is_listed_with_where_it_was_placed() {
    let mut pipeline = RenderPipeline::new();
    let mut fixture = PipelineFixture::<TaffyLayoutAdapter>::default();
    let mon = MonitorId::new("DP-1");
    let child = VNode::new_module(
        ModuleParams::new(ModuleName::new("clock"), None, ModuleOptions::default()),
        ElementSelectors::default(),
        Interactions::default(),
    );
    let port = TestModulePort::new(child);

    let outcome = process_monitor(&mut pipeline, &port, fixture.ctx(&mon)).expect("rendered");

    let names: Vec<&str> = outcome
        .child_layouts()
        .iter()
        .map(|layout| layout.key().name().as_str())
        .collect();
    assert_eq!(names, ["clock"]);
}

/// The `.root` rule of a sheet, as a resolver.
struct Sheet(Box<dyn ParsedStyleSheetPort>);

impl StyleResolverPort for Sheet {
    fn resolve_style(
        &self,
        query: &ElementQuery<'_>,
        inherited: &InheritedStyle,
    ) -> (ComputedStyle, InheritedStyle) {
        self.0.resolve_style(query, inherited)
    }
}

/// The overhang and buffer size of a root with a 2px bottom border outside its content, drawn
/// in a 30x20 space under `role`.
fn underlined_root(role: TreeRole) -> (u32, Size) {
    const CSS: &str = "flex { box-sizing: content-box; border-bottom: 2px solid #ff0000; }";
    let name = StyleSheetName::new("bar").expect("a name");
    let sheet = LightningCssAdapter::new().parse_stylesheet(name, CSS);
    let resolver = Sheet(sheet.expect("a sheet"));
    let root = VNode::new_flex(
        Vec::new(),
        ElementSelectors::default(),
        Interactions::default(),
    );
    let mut fixture = PipelineFixture::<TaffyLayoutAdapter>::default();
    let mon = MonitorId::new("DP-1");
    let mut ctx = fixture.ctx(&mon);
    ctx.style_resolver = &resolver;
    ctx.tree_role = role;
    ctx.current_bounds = Some(Rect::new(Position::new(0, 0), Size::new(30, 20)));
    ctx.current_constraint = SizeConstraint::new(Some(30), Some(20));

    let port = TestModulePort::new(root);
    let outcome = process_monitor(&mut RenderPipeline::new(), &port, ctx).expect("rendered");

    let (buffer, _) = outcome.buffer().expect("painted");
    (outcome.overhang(), *buffer.size())
}

#[test]
fn a_bar_root_grows_past_its_bounds_by_the_border_outside_them() {
    assert_eq!(underlined_root(TreeRole::BarRoot), (2, Size::new(30, 22)));
}

#[test]
fn an_embedded_module_keeps_to_its_bounds() {
    assert_eq!(underlined_root(TreeRole::Placed), (0, Size::new(30, 20)));
}
