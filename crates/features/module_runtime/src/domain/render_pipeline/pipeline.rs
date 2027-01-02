//! The state a module keeps across renders, per monitor, and the phase methods that run against it.
use super::context::EmbedState;
use super::floating_phase::{FloatingCache, FloatingContentCaches};
use super::pass_log::PassSite;
use crate::domain::render_pipeline::context::{DiffInput, LayoutContext, PipelineDiff};
use crate::domain::render_pipeline::layout_phase::layout_pipeline;
use crate::domain::render_pipeline::outcome::{PipelineLayout, RenderOutcome};
use crate::domain::render_pipeline::phases::{
    ScaledCanvasFactory, diff_pipeline, paint_timed, timed_in,
};
use crate::domain::stats::{ModuleStats, PassEnd, PassTimings, Segment, Stage};
use crate::ports::AnyModulePort;
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_images::domain::picture::Status;
use cranky_images::ports::SourceHold;
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::render::RenderBuffer;
use cranky_primitives::{ChildSizesMap, MonitorId};
use cranky_render::layout_engine::domain::{GrowthAxis, RenderNode};
use cranky_render::layout_engine::ports::LayoutEnginePort;
use cranky_render::vdom::domain::{ImageUses, InteractionContext, VNode};
use cranky_render::vdom::ports::VdomDiffPort;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// `bounds`, when the root grows on `axis`, made as much longer there as the root's box reaches
/// past them; bounds with no area stay without one.
fn grown(bounds: Option<Rect>, axis: Option<GrowthAxis>, render_node: &RenderNode) -> Option<Rect> {
    let bounds = bounds?;
    let Some(axis) = axis else {
        return Some(bounds);
    };
    let overhang = render_node.overhang(axis);
    let grow = |length: u32| match length {
        0 => 0,
        length => length.saturating_add(overhang),
    };
    let (width, height) = (bounds.width(), bounds.height());
    let size = match axis {
        GrowthAxis::Width => Size::new(grow(width), height),
        GrowthAxis::Height => Size::new(width, grow(height)),
    };
    Some(Rect::new(Position::new(bounds.x(), bounds.y()), size))
}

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
    /// [`PipelineDiff::declared_sheets`] of each monitor's last layout.
    styled_sheets: HashMap<MonitorId, usize>,
    last_interactions: HashMap<MonitorId, Option<InteractionContext>>,
    /// The sources of the last tree laid out on each monitor and what the store had for them.
    image_uses: HashMap<MonitorId, ImageUses>,
    /// Keeps the sources of the last tree of each monitor in the store.
    image_holds: HashMap<MonitorId, SourceHold>,
    /// Last `(StyledNode, RenderNode)` per floating kind — lets
    /// `layout_floating` skip re-laying-out unchanged floating content.
    popup_content_cache: FloatingCache,
    panel_content_cache: FloatingCache,
    tooltip_content_cache: FloatingCache,
    /// Where every pass is counted: the entry of the module's name, or a private one that is in no
    /// table.
    stats: Arc<ModuleStats>,
    /// The `<bar>/<module>` name the debug line of a pass carries, empty when the module has none.
    label: String,
    /// The timings of the pass in flight, written to `stats` when it ends.
    pub(super) pass: PassTimings,
}

impl RenderPipeline {
    /// Creates a pipeline with no monitor rendered yet, so the first render on each monitor runs
    /// every phase.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// This pipeline counting its passes in `stats` instead of in the private entry it starts with.
    #[must_use]
    pub fn with_stats(mut self, stats: Arc<ModuleStats>) -> Self {
        self.stats = stats;
        self
    }

    /// This pipeline naming `label`, a `<bar>/<module>` name, in its debug line of each pass.
    #[must_use]
    pub fn with_label(mut self, label: Option<String>) -> Self {
        self.label = label.unwrap_or_default();
        self
    }

    pub(super) fn label(&self) -> &str {
        &self.label
    }

    /// The entry this pipeline counts its passes in.
    #[must_use]
    pub const fn stats(&self) -> &Arc<ModuleStats> {
        &self.stats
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
    pub(crate) fn styled_sheets(&self, monitor_id: &MonitorId) -> usize {
        self.styled_sheets.get(monitor_id).copied().unwrap_or(0)
    }

    /// Records the sheets the monitor is styled with now. When they grew, floating content laid
    /// out with the earlier ones is dropped, since it may be unchanged but styled anew.
    pub(crate) fn restyle(&mut self, monitor_id: &MonitorId, declared_sheets: usize) {
        if self.styled_sheets(monitor_id) == declared_sheets {
            return;
        }
        self.styled_sheets
            .insert(monitor_id.clone(), declared_sheets);
        self.popup_content_cache.remove(monitor_id);
        self.panel_content_cache.remove(monitor_id);
        self.tooltip_content_cache.remove(monitor_id);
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

    #[must_use]
    pub(crate) const fn image_uses(&self) -> &HashMap<MonitorId, ImageUses> {
        &self.image_uses
    }

    pub(crate) const fn image_uses_mut(&mut self) -> &mut HashMap<MonitorId, ImageUses> {
        &mut self.image_uses
    }

    pub(crate) const fn image_holds_mut(&mut self) -> &mut HashMap<MonitorId, SourceHold> {
        &mut self.image_holds
    }

    /// Whether a picture the last layout of any monitor asked for is still loading.
    #[must_use]
    pub(crate) fn waits_for_images(&self) -> bool {
        self.image_uses
            .values()
            .flatten()
            .any(|(_, status)| *status == Status::Pending)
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
        self.styled_sheets.retain(|id, _| live.contains(id));
        self.last_interactions.retain(|id, _| live.contains(id));
        self.image_uses.retain(|id, _| live.contains(id));
        self.image_holds.retain(|id, _| live.contains(id));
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

    /// Paints the bar tree of `monitor_id` again as it stands, at the bounds it was last painted
    /// at, for a change that needs no layout: the buffer, where it goes and how far it grew on
    /// `growth`. `None` when it was never painted.
    pub(crate) fn repaint<F: CanvasFactory>(
        &self,
        (monitor_id, growth): (&MonitorId, Option<GrowthAxis>),
        canvases: ScaledCanvasFactory<'_, F>,
    ) -> Option<(RenderBuffer, Position, u32)> {
        let tree = self.render_trees.get(monitor_id)?;
        let bounds = self.rendered_bounds.get(monitor_id).copied();
        let (buffer, position, _) = paint_timed(tree, grown(bounds, growth, tree), canvases)?;
        let overhang = growth.map_or(0, |axis| tree.overhang(axis));
        Some((buffer, position, overhang))
    }

    pub(crate) fn paint<F: CanvasFactory, E: LayoutEnginePort>(
        &mut self,
        render_node: &RenderNode,
        ctx: &mut LayoutContext<'_, F, E>,
    ) -> Option<(RenderBuffer, Position)> {
        let current_bounds = ctx.current_bounds;
        let painted_bounds = grown(current_bounds, ctx.growth(), render_node);
        let canvases = ScaledCanvasFactory::new(ctx.canvas_factory, ctx.scale);
        let painted = {
            let _stage = self.stats.enter(Stage::Paint);
            paint_timed(render_node, painted_bounds, canvases)
        };
        if let Some(bounds) = current_bounds.filter(|rect| rect.width() > 0 && rect.height() > 0) {
            self.rendered_bounds.insert(ctx.monitor_id.clone(), bounds);
        }
        let (buffer, position, took) = painted?;
        self.pass.set(Segment::Paint, took);
        self.pass.set(Segment::PaintBar, took);
        Some((buffer, position))
    }

    /// Runs every phase of one render on the context's monitor: asks `port` for its tree, which
    /// `differ` compares with the last one, then lays out and paints what changed.
    pub(crate) fn render<F: CanvasFactory, E: LayoutEnginePort>(
        &mut self,
        (port, differ): (&dyn AnyModulePort, &dyn VdomDiffPort),
        ctx: LayoutContext<'_, F, E>,
    ) -> Option<RenderOutcome> {
        let diff = self.diff(port, ctx.diff_input(differ))?;
        self.layout_and_paint(diff, ctx)
    }

    /// Lays out and paints what the diff phase found on the context's monitor, or `None` when the
    /// layout phase produced nothing, and writes the pass, whichever way it went.
    pub(crate) fn layout_and_paint<F: CanvasFactory, E: LayoutEnginePort>(
        &mut self,
        diff: PipelineDiff,
        mut ctx: LayoutContext<'_, F, E>,
    ) -> Option<RenderOutcome> {
        self.pass = diff.timings();
        let outcome = self.laid_out_and_painted(diff, &mut ctx);
        let pass = std::mem::take(&mut self.pass);
        self.stats.record_rendered(ctx.monitor_id, &pass);
        PassSite::new(&self.label, ctx.monitor_id).log(&pass, PassEnd::Rendered);
        outcome
    }

    /// The layout and the paint of one pass, each timed into the pass in flight.
    fn laid_out_and_painted<F: CanvasFactory, E: LayoutEnginePort>(
        &mut self,
        diff: PipelineDiff,
        ctx: &mut LayoutContext<'_, F, E>,
    ) -> Option<RenderOutcome> {
        let stats = Arc::clone(&self.stats);
        let (layout, took) = timed_in(&stats, Stage::Layout, || self.layout(diff, ctx));
        self.pass.set(Segment::Layout, took);
        let layout = layout?;
        let buffer = self.paint(layout.render_tree(), ctx);
        let overhang = ctx
            .growth()
            .map_or(0, |axis| layout.render_tree().overhang(axis));
        Some(RenderOutcome::new(layout, buffer, ctx.scale).with_overhang(overhang))
    }
}
