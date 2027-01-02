//! Stand-ins for the render pipeline's differ, style resolver and layout engine, and a fixture that
//! owns what one render borrows.

use crate::ports::AnyModulePort;
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_canvas::ports::text::TextMeasurer;
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::{Position, Scale, Size};
use cranky_render::vdom::domain::VNode;

use super::canvas::MockCanvasFactory;

/// A differ that reports no change for equal trees and a full replacement otherwise.
#[derive(Debug, Default, Clone)]
pub struct MockVdomDiff;

impl cranky_render::vdom::ports::VdomDiffPort for MockVdomDiff {
    fn diff<'a>(
        &self,
        old_tree: Option<&'a VNode>,
        new_tree: &'a VNode,
    ) -> cranky_render::vdom::domain::DiffResult {
        replace_unless_equal(old_tree, new_tree)
    }
}

/// No change when `new_tree` equals `old_tree`, else a replacement of the whole tree.
fn replace_unless_equal(
    old_tree: Option<&VNode>,
    new_tree: &VNode,
) -> cranky_render::vdom::domain::DiffResult {
    if old_tree.is_some_and(|old| old == new_tree) {
        cranky_render::vdom::domain::DiffResult::unchanged()
    } else {
        cranky_render::vdom::domain::DiffResult::new(cranky_render::vdom::domain::Patch::Replace {
            old_node_id: cranky_render::vdom::domain::NodeId::new(),
            new_node: Box::new(new_tree.clone()),
        })
    }
}

/// A style resolver that resolves every element to the default style.
#[derive(Debug, Default, Clone)]
pub struct MockStyleResolver;

impl cranky_render::styling::ports::StyleResolverPort for MockStyleResolver {
    fn resolve_style(
        &self,
        _query: &cranky_render::styling::domain::ElementQuery<'_>,
        _inherited: &cranky_render::styling::domain::InheritedStyle,
    ) -> (
        cranky_render::styling::domain::ComputedStyle,
        cranky_render::styling::domain::InheritedStyle,
    ) {
        (
            cranky_render::styling::domain::ComputedStyle::default(),
            cranky_render::styling::domain::InheritedStyle::default(),
        )
    }
}

/// The bar view every fixture context renders for: the main bar on the top edge.
static MAIN_BAR_VIEW: std::sync::LazyLock<crate::ports::BarView> =
    std::sync::LazyLock::new(crate::ports::BarView::default);

/// Owns everything a `LayoutContext` borrows, so a test builds one per render in one call:
/// scale 1, no bounds, constraint, child sizes or interaction, which the test then sets.
#[derive(Debug, Default)]
pub struct PipelineFixture<E> {
    resolver: MockStyleResolver,
    factory: MockCanvasFactory,
    images: super::FakeImageStore,
    child_errors: std::collections::HashMap<cranky_primitives::ModuleKey, String>,
    engine: E,
    popup_engine: E,
    panel_engine: E,
    tooltip_engine: E,
    scroll_positions: crate::domain::ScrollPositions,
}

impl<E: cranky_render::layout_engine::ports::LayoutEnginePort> PipelineFixture<E> {
    /// The store the contexts this fixture builds read pictures from.
    #[must_use]
    pub const fn images(&self) -> &super::FakeImageStore {
        &self.images
    }

    /// A layout context on `monitor_id` over what the fixture owns.
    pub fn ctx<'a>(
        &'a mut self,
        monitor_id: &'a MonitorId,
    ) -> crate::domain::LayoutContext<'a, MockCanvasFactory, E> {
        crate::domain::LayoutContext {
            monitor_id,
            bar_view: &MAIN_BAR_VIEW,
            tree_role: cranky_render::vdom::domain::styling_bridge::TreeRole::Placed,
            scale: Scale::new(1.0),
            style_resolver: &self.resolver,
            images: &self.images,
            child_errors: &self.child_errors,
            current_bounds: None,
            current_constraint: cranky_primitives::SizeConstraint::none(),
            current_child_sizes: None,
            interaction_context: None,
            scroll_positions: &mut self.scroll_positions,
            canvas_factory: &mut self.factory,
            layout_engine: &mut self.engine,
            popup_layout_engine: &mut self.popup_engine,
            panel_layout_engine: &mut self.panel_engine,
            tooltip_layout_engine: &mut self.tooltip_engine,
        }
    }
}

/// Runs every phase of one render on the context's monitor, as the event loop does, comparing
/// trees with `MockVdomDiff`.
pub fn process_monitor<F: CanvasFactory, E>(
    pipeline: &mut crate::domain::RenderPipeline,
    port: &dyn AnyModulePort,
    ctx: crate::domain::LayoutContext<'_, F, E>,
) -> Option<crate::domain::RenderOutcome>
where
    E: cranky_render::layout_engine::ports::LayoutEnginePort,
{
    let diff = pipeline.diff(port, ctx.diff_input(&MockVdomDiff))?;
    pipeline.layout_and_paint(diff, ctx)
}

/// A layout engine that lays every tree out as one 10 by 10 rect.
#[derive(Debug, Default, Clone)]
pub struct MockLayoutEngine;

impl cranky_render::layout_engine::ports::LayoutEnginePort for MockLayoutEngine {
    fn calculate_layout(
        &mut self,
        _root: cranky_render::layout_engine::domain::LayoutRoot,
        _measurer: &mut dyn TextMeasurer,
    ) -> Result<
        cranky_render::layout_engine::domain::RenderNode,
        cranky_render::layout_engine::domain::LayoutError,
    > {
        Ok(cranky_render::layout_engine::domain::RenderNode::Rect {
            path: cranky_render::layout_engine::domain::NodePath::root_in(
                cranky_render::layout_engine::domain::SurfaceSpace::Bar,
            ),
            node_key: None,
            rect: cranky_primitives::geometry::Rect::new(Position::new(0, 0), Size::new(10, 10)),
            style: cranky_render::styling::domain::ComputedStyle::default(),
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        })
    }
}
