//! The inputs and services of one pipeline run.
//!
//! The layout context the event loop hands in, the view of it the diff phase compares, the diff
//! result the diff phase passes to the layout phase,
//! the adapters injected when the actor is built, and the embedded-child settle state.
use crate::domain::Change;
use crate::domain::ScrollPositions;
use crate::domain::stats::PassTimings;
use crate::ports::BarView;
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_images::ports::{ImageStorePort, NoImages};
use cranky_primitives::geometry::{Rect, Scale};
use cranky_primitives::{ChildSizesMap, Edge, ModuleKey, MonitorId, SizeConstraint};
use cranky_render::layout_engine::domain::GrowthAxis;
use cranky_render::layout_engine::ports::LayoutEnginePort;
use cranky_render::styling::ports::StyleResolverPort;
use cranky_render::vdom::domain::styling_bridge::TreeRole;
use cranky_render::vdom::domain::{InteractionContext, VNode};
use cranky_render::vdom::ports::VdomDiffPort;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Everything one module's layout and paint phases need on one monitor.
///
/// The monitor and its scale, the style resolver, the space it may take, child sizes, pointer
/// state and the layout engines it lays out with.
pub struct LayoutContext<'a, F: CanvasFactory, E: LayoutEnginePort> {
    /// The monitor this render is for, which keys every piece of state the pipeline keeps.
    pub monitor_id: &'a MonitorId,
    /// The monitor's output scale, used to measure text and to size the painted buffer.
    pub scale: Scale,
    /// The bar the module belongs to, which keys every module its tree embeds, as the module's
    /// script sees it when it renders on this monitor.
    pub bar_view: &'a BarView,
    /// Whether the module is its bar's root, whose top element the `bar` selector matches.
    pub tree_role: TreeRole,
    /// Resolves the module's stylesheets against each node of its tree.
    pub style_resolver: &'a dyn StyleResolverPort,
    /// The pictures the module's `ui.image` sources name; asking it for one it does not know
    /// starts loading it.
    pub images: &'a dyn ImageStorePort,
    /// Terminal lazy-spawn failures for this module's own children, keyed by
    /// the failed child's `ModuleKey` — pre-filtered from the hub's
    /// site-keyed map, since this module only ever needs to know about its
    /// own embedding sites. Consulted right before style resolution to swap
    /// a failed `Module` node for an error placeholder.
    pub child_errors: &'a HashMap<ModuleKey, String>,
    /// Still used for the module's own painted position — where its buffer
    /// goes on whatever surface it lives on. No longer consulted for sizing:
    /// see `current_constraint`.
    pub current_bounds: Option<Rect>,
    /// What this module's own layout may use as available space, per axis —
    /// for the root, always both axes pinned to its layer-surface bounds;
    /// for an embedded module, only the axes its parent's CSS pinned. Never
    /// derived from `current_bounds`, so a parent resizing a child's slot
    /// can't feed back into a bigger slot next frame — see decision 10.
    pub current_constraint: SizeConstraint,
    /// Sizes embedded child modules last reported on this monitor, used to size their host boxes.
    pub current_child_sizes: Option<&'a ChildSizesMap>,
    /// The hovered, pressed and focused nodes on this monitor, which drive pseudo-class styles.
    pub interaction_context: Option<InteractionContext>,
    /// Where the scrolling boxes of this module are scrolled to, which a fresh layout is placed
    /// at.
    pub scroll_positions: &'a mut ScrollPositions,
    /// Makes the text measurer layout uses and the canvas the paint phase draws into.
    pub canvas_factory: &'a mut F,
    /// Incremental layout engine for the module's own bar tree.
    pub layout_engine: &'a mut E,
    /// Separate from `layout_engine`, and from each other, so laying out a
    /// popup, panel or tooltip's content never disturbs the bar tree's
    /// incremental layout state — or each other's, when more than one is
    /// open at once. Each engine instance tracks a single tree.
    pub popup_layout_engine: &'a mut E,
    /// Layout engine reserved for the module's panel content.
    pub panel_layout_engine: &'a mut E,
    /// Layout engine reserved for the module's tooltip content.
    pub tooltip_layout_engine: &'a mut E,
}

impl<F: CanvasFactory, E: LayoutEnginePort> std::fmt::Debug for LayoutContext<'_, F, E> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LayoutContext")
            .field("monitor_id", &self.monitor_id)
            .field("scale", &self.scale)
            .field("current_bounds", &self.current_bounds)
            .field("current_constraint", &self.current_constraint)
            .field("child_errors", &self.child_errors)
            .field("current_child_sizes", &self.current_child_sizes)
            .field("interaction_context", &self.interaction_context)
            .finish_non_exhaustive()
    }
}

impl<F: CanvasFactory, E: LayoutEnginePort> LayoutContext<'_, F, E> {
    /// The axis this render's root may outgrow its bounds on, as [`root_growth`] finds it.
    #[must_use]
    pub(crate) fn growth(&self) -> Option<GrowthAxis> {
        root_growth(self.tree_role, self.bar_view)
    }

    /// The monitor, bounds, child sizes and pointer state of this render, for the diff phase to
    /// compare with `vdom_diff` against the last render on that monitor.
    #[must_use]
    pub(crate) fn diff_input<'b>(&'b self, vdom_diff: &'b dyn VdomDiffPort) -> DiffInput<'b> {
        DiffInput {
            monitor_id: self.monitor_id,
            bar: self.bar_view,
            vdom_diff,
            images: self.images,
            bounds: self.current_bounds,
            child_sizes: self.current_child_sizes,
            interaction: self.interaction_context.as_ref(),
        }
    }
}

/// The axis a surface's root may outgrow its bounds on: across the edge its bar is on, so that a
/// `content-box` border there is drawn outside the bar. `None` for an embedded module and for a
/// bar on no edge.
#[must_use]
pub(crate) fn root_growth(tree_role: TreeRole, bar_view: &BarView) -> Option<GrowthAxis> {
    if tree_role != TreeRole::BarRoot {
        return None;
    }
    Some(match bar_view.edge()? {
        Edge::Top | Edge::Bottom => GrowthAxis::Height,
        Edge::Left | Edge::Right => GrowthAxis::Width,
    })
}

/// What the diff phase compares with the last render on one monitor.
///
/// The bounds, child sizes and pointer state a render is made with, which are compared with those
/// of the last render on that monitor, and the differ that compares the script's new tree with the
/// last one.
#[derive(Clone, Copy)]
pub struct DiffInput<'a> {
    /// The monitor whose last render the inputs are compared with.
    pub monitor_id: &'a MonitorId,
    /// The bar the script renders for on this monitor.
    pub bar: &'a BarView,
    /// Compares the script's new tree with the one it rendered last on this monitor.
    pub vdom_diff: &'a dyn VdomDiffPort,
    /// The pictures the tree's `ui.image` sources name, whose state decides whether a render
    /// whose tree is equal is still new.
    pub images: &'a dyn ImageStorePort,
    /// Where the module is placed on this monitor now, if anywhere.
    pub bounds: Option<Rect>,
    /// Sizes its embedded child modules reported on this monitor.
    pub child_sizes: Option<&'a ChildSizesMap>,
    /// The hovered, pressed and focused nodes on this monitor.
    pub interaction: Option<&'a InteractionContext>,
}

impl std::fmt::Debug for DiffInput<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DiffInput")
            .field("monitor_id", &self.monitor_id)
            .field("bounds", &self.bounds)
            .field("child_sizes", &self.child_sizes)
            .field("interaction", &self.interaction)
            .finish_non_exhaustive()
    }
}

/// What the diff phase found on one monitor: the script's new tree and which inputs changed, which
/// decides whether the layout phase lays it out again or reuses the last tree.
#[derive(Debug, Clone, PartialEq)]
pub struct PipelineDiff {
    pub(super) new_vdom: VNode,
    pub(super) vdom: Change,
    pub(super) bounds: Change,
    pub(super) child_sizes: Change,
    /// How many sheet declarations the module's libraries had made when the script rendered.
    pub(super) declared_sheets: usize,
    /// What the script and the diff phase took, for the pass to write with the rest.
    pub(super) timings: PassTimings,
}

impl PipelineDiff {
    #[must_use]
    pub(crate) const fn timings(&self) -> PassTimings {
        self.timings
    }

    #[must_use]
    pub(crate) const fn new_vdom(&self) -> &VNode {
        &self.new_vdom
    }

    #[must_use]
    pub(crate) const fn vdom_dirty(&self) -> bool {
        self.vdom.is_changed()
    }

    #[must_use]
    pub(crate) const fn bounds_changed(&self) -> bool {
        self.bounds.is_changed()
    }

    #[must_use]
    pub(crate) const fn child_sizes_changed(&self) -> bool {
        self.child_sizes.is_changed()
    }

    #[must_use]
    pub(crate) const fn declared_sheets(&self) -> usize {
        self.declared_sheets
    }
}

/// The adapters one module's render pipeline works with: the vdom differ of its diff phase, the
/// style resolver of its layout phase, and the canvas factory it measures text and paints with.
pub struct RenderServices<F: CanvasFactory> {
    pub(crate) canvas_factory: F,
    pub(crate) style_resolver: Arc<dyn StyleResolverPort>,
    pub(crate) vdom_diff: Arc<dyn VdomDiffPort>,
    pub(crate) images: Arc<dyn ImageStorePort>,
}

impl<F: CanvasFactory> std::fmt::Debug for RenderServices<F> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RenderServices")
            .finish_non_exhaustive()
    }
}

impl<F: CanvasFactory> RenderServices<F> {
    /// Services made of `canvas_factory`, `style_resolver` and `vdom_diff`.
    #[must_use]
    pub fn new(
        canvas_factory: F,
        style_resolver: Arc<dyn StyleResolverPort>,
        vdom_diff: Arc<dyn VdomDiffPort>,
    ) -> Self {
        Self {
            canvas_factory,
            style_resolver,
            vdom_diff,
            images: Arc::new(NoImages::new()),
        }
    }

    /// These services reading the pictures of `ui.image` sources from `images`, instead of the
    /// empty store they start with.
    #[must_use]
    pub fn with_images(mut self, images: Arc<dyn ImageStorePort>) -> Self {
        self.images = images;
        self
    }
}

/// Per-monitor bookkeeping for a module embedded in someone else's tree.
#[derive(Debug, Default)]
pub(super) struct EmbedState {
    /// Width the layout was last pinned to (`None`: unpinned).
    settled_widths: HashMap<MonitorId, Option<u32>>,
    /// Consecutive evaluations a floating surface was held back waiting for
    /// an embedded child to settle (see `floating_phase::gate`).
    gate_rounds: HashMap<MonitorId, u8>,
}

impl EmbedState {
    /// Records the width this monitor was laid out at; true when it differs
    /// from the last one recorded (or nothing was recorded yet).
    pub(crate) fn settle(&mut self, monitor_id: &MonitorId, width: Option<u32>) -> bool {
        self.settled_widths.insert(monitor_id.clone(), width) != Some(width)
    }

    pub(crate) const fn gate_rounds_mut(&mut self) -> &mut HashMap<MonitorId, u8> {
        &mut self.gate_rounds
    }

    pub(crate) fn retain_monitors(&mut self, live: &HashSet<MonitorId>) {
        self.settled_widths.retain(|id, _| live.contains(id));
        self.gate_rounds.retain(|id, _| live.contains(id));
    }
}
