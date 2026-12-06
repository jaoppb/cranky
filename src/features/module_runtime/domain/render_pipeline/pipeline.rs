//! The state a module keeps across renders, per monitor, and the phase methods that run against it.
use super::context::EmbedState;
use super::floating_phase::{FloatingCache, FloatingContentCaches};
use crate::features::module_runtime::domain::render_pipeline::context::{
    DiffInput, LayoutContext, PipelineDiff,
};
use crate::features::module_runtime::domain::render_pipeline::layout_phase::layout_pipeline;
use crate::features::module_runtime::domain::render_pipeline::outcome::{
    PipelineLayout, RenderOutcome,
};
use crate::features::module_runtime::domain::render_pipeline::phases::{
    ScaledCanvasFactory, diff_pipeline, paint_pipeline,
};
use crate::features::module_runtime::ports::AnyModulePort;
use crate::features::render::layout_engine::domain::RenderNode;
use crate::features::render::layout_engine::ports::LayoutEnginePort;
use crate::features::render::vdom::domain::{InteractionContext, VNode};
use crate::shared::canvas::ports::canvas::CanvasFactory;
use crate::shared::primitives::geometry::{Position, Rect, Size};
use crate::shared::primitives::render::RenderBuffer;
use crate::shared::primitives::{ChildSizesMap, MonitorId};
use std::collections::{HashMap, HashSet};

/// Per-monitor state one module keeps between renders (its last VDOM and render trees, reported
/// sizes, painted bounds, floating caches) so a render whose inputs did not change skips work.
#[derive(Debug, Default)]
pub struct RenderPipeline {
    sizes: HashMap<MonitorId, Size>,
    pub(super) embed: EmbedState,
    rendered_bounds: HashMap<MonitorId, Rect>,
    render_trees: HashMap<MonitorId, RenderNode>,
    vdom_trees: HashMap<MonitorId, VNode>,
    last_child_sizes: HashMap<MonitorId, Option<ChildSizesMap>>,
    last_interactions: HashMap<MonitorId, Option<InteractionContext>>,
    /// Last `(StyledNode, RenderNode)` per floating kind — lets
    /// `layout_floating` skip re-laying-out unchanged floating content.
    popup_content_cache: FloatingCache,
    panel_content_cache: FloatingCache,
    tooltip_content_cache: FloatingCache,
}

impl RenderPipeline {
    /// Creates a pipeline with no monitor rendered yet, so the first render on each monitor runs
    /// every phase.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub(crate) const fn sizes(&self) -> &HashMap<MonitorId, Size> {
        &self.sizes
    }

    pub(crate) const fn sizes_mut(&mut self) -> &mut HashMap<MonitorId, Size> {
        &mut self.sizes
    }

    #[must_use]
    pub(crate) const fn rendered_bounds(&self) -> &HashMap<MonitorId, Rect> {
        &self.rendered_bounds
    }

    #[must_use]
    pub(crate) const fn render_trees(&self) -> &HashMap<MonitorId, RenderNode> {
        &self.render_trees
    }

    pub(crate) const fn render_trees_mut(&mut self) -> &mut HashMap<MonitorId, RenderNode> {
        &mut self.render_trees
    }

    #[must_use]
    pub(crate) const fn vdom_trees(&self) -> &HashMap<MonitorId, VNode> {
        &self.vdom_trees
    }

    pub(crate) const fn vdom_trees_mut(&mut self) -> &mut HashMap<MonitorId, VNode> {
        &mut self.vdom_trees
    }

    #[must_use]
    pub(crate) const fn last_child_sizes(&self) -> &HashMap<MonitorId, Option<ChildSizesMap>> {
        &self.last_child_sizes
    }

    pub(crate) const fn last_child_sizes_mut(
        &mut self,
    ) -> &mut HashMap<MonitorId, Option<ChildSizesMap>> {
        &mut self.last_child_sizes
    }

    #[must_use]
    pub(crate) const fn last_interactions(
        &self,
    ) -> &HashMap<MonitorId, Option<InteractionContext>> {
        &self.last_interactions
    }

    pub(crate) const fn last_interactions_mut(
        &mut self,
    ) -> &mut HashMap<MonitorId, Option<InteractionContext>> {
        &mut self.last_interactions
    }

    /// Disjoint mutable borrows of all three floating-content caches at once.
    pub(crate) const fn floating_content_caches_mut(&mut self) -> FloatingContentCaches<'_> {
        FloatingContentCaches {
            popup: &mut self.popup_content_cache,
            panel: &mut self.panel_content_cache,
            tooltip: &mut self.tooltip_content_cache,
        }
    }

    /// Drops every per-monitor entry for a monitor not in `live` — nothing
    /// else here ever removes an entry, so a disconnected monitor would
    /// otherwise keep its render state alive forever.
    pub(crate) fn retain_monitors(&mut self, live: &HashSet<MonitorId>) {
        self.sizes.retain(|id, _| live.contains(id));
        self.embed.retain_monitors(live);
        self.rendered_bounds.retain(|id, _| live.contains(id));
        self.render_trees.retain(|id, _| live.contains(id));
        self.vdom_trees.retain(|id, _| live.contains(id));
        self.last_child_sizes.retain(|id, _| live.contains(id));
        self.last_interactions.retain(|id, _| live.contains(id));
        self.popup_content_cache.retain(|id, _| live.contains(id));
        self.panel_content_cache.retain(|id, _| live.contains(id));
        self.tooltip_content_cache.retain(|id, _| live.contains(id));
    }
}

impl RenderPipeline {
    /// Renders the module for the input's monitor and returns what changed, or `None` when the
    /// tree, bounds, child sizes and interaction all match the last render on that monitor.
    #[must_use]
    pub fn diff(&self, port: &dyn AnyModulePort, input: DiffInput<'_>) -> Option<PipelineDiff> {
        diff_pipeline(self, port, input)
    }

    /// Lays out the diffed tree and its floating content on the context's monitor, returning the
    /// render tree, the floating layouts and the size change and child module layouts to report.
    ///
    /// Returns `None` when the layout engine fails, or when nothing is dirty and no earlier tree
    /// exists.
    pub fn layout<F: CanvasFactory, E: LayoutEnginePort>(
        &mut self,
        diff: PipelineDiff,
        ctx: &mut LayoutContext<'_, F, E>,
    ) -> Option<PipelineLayout> {
        layout_pipeline(self, diff, ctx)
    }

    pub(crate) fn paint<F: CanvasFactory, E: LayoutEnginePort>(
        &mut self,
        render_node: &RenderNode,
        ctx: &mut LayoutContext<'_, F, E>,
    ) -> Option<(RenderBuffer, Position)> {
        let current_bounds = ctx.current_bounds;
        let canvases = ScaledCanvasFactory::new(ctx.canvas_factory, ctx.scale);
        let res = paint_pipeline(render_node, current_bounds, canvases);
        if let Some(bounds) = current_bounds.filter(|rect| rect.width() > 0 && rect.height() > 0) {
            self.rendered_bounds.insert(ctx.monitor_id.clone(), bounds);
        }
        res
    }

    /// Lays out and paints what the diff phase found on the context's monitor, or `None` when the
    /// layout phase produced nothing.
    pub(crate) fn layout_and_paint<F: CanvasFactory, E: LayoutEnginePort>(
        &mut self,
        diff: PipelineDiff,
        mut ctx: LayoutContext<'_, F, E>,
    ) -> Option<RenderOutcome> {
        let layout = self.layout(diff, &mut ctx)?;
        let buffer = self.paint(layout.render_tree(), &mut ctx);
        Some(RenderOutcome::new(layout, buffer, ctx.scale))
    }
}
