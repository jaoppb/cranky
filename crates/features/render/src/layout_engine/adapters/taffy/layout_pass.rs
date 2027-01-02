use super::TaffyLayoutAdapter;
use super::calc_resolve::resolve_pending_calcs;
use super::diff::diff;
use super::natural_rows::keep_natural_rows;
use super::reconciler::{LayoutState, apply_patch, build_layout_state};
use super::render_tree::{TaffyNode, build_render_tree};
use super::tree_builder::TaffyTreeBuilder;
use super::tree_builder::outer_dimension;
use super::wrapped::{LeafMeasure, Settled, WrappedLeaves};
use crate::layout_engine::domain::{GrowthAxis, LayoutError, LayoutRoot, RenderNode, StyledNode};
use crate::styling::domain::ComputedStyle;
use cranky_canvas::ports::text::TextMeasurer;
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::Size;
use cranky_primitives::numeric::f32_to_u32;
use taffy::compute::compute_leaf_layout;
use taffy::style::Style;
use taffy::tree::NodeId;

/// A pinned axis becomes a definite available space; an unpinned axis is
/// `MaxContent` — "as much room as the content wants" — which is exactly
/// what an entirely unconstrained layout already used on both axes, so a
/// fully-`None` `SizeConstraint` reproduces today's intrinsic-everywhere
/// behaviour unchanged.
fn axis_available_space(pinned: Option<u32>) -> taffy::style::AvailableSpace {
    pinned.map_or(taffy::style::AvailableSpace::MaxContent, |px| {
        taffy::style::AvailableSpace::Definite(f32::from(u16::try_from(px).unwrap_or(u16::MAX)))
    })
}

impl TaffyLayoutAdapter {
    /// Pins the root's size to `constraint` and returns the style to
    /// restore afterwards. A pinned axis is the embedding module's host box,
    /// which the child fills (the Shadow DOM split): the root takes the
    /// pinned size itself, not merely the room to grow into, so `1fr`
    /// tracks and `space-between` have a definite box to distribute.
    fn pin_root(
        &mut self,
        root: NodeId,
        (constraint, outside): (SizeConstraint, (f32, f32)),
    ) -> Result<Style, LayoutError> {
        let engine_err = |error: taffy::TaffyError| LayoutError::EngineError(error.to_string());
        let original = self.taffy.style(root).map_err(engine_err)?.clone();
        let mut pinned = original.clone();
        if let Some(width) = constraint.width() {
            pinned.size.width = outer_dimension(width, outside.0);
        }
        if let Some(height) = constraint.height() {
            pinned.size.height = outer_dimension(height, outside.1);
        }
        self.taffy.set_style(root, pinned).map_err(engine_err)?;
        Ok(original)
    }

    pub(super) fn layout_pass(
        &mut self,
        root: &LayoutRoot,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<RenderNode, LayoutError> {
        let node = root.node();
        let constraint = root.constraint();
        let new_state = self.reconcile(node, measurer)?;
        let root_node_id = new_state.root_node;
        let available_space = taffy::geometry::Size {
            width: axis_available_space(constraint.width()),
            height: axis_available_space(constraint.height()),
        };
        let leaves = WrappedLeaves::collect(&new_state);
        let mut pass = LeafMeasure::new(&leaves, measurer);
        let outside = pinned_outside(new_state.layout.style(), root.growth());
        let unpinned_root = self.measure_and_pin(&mut pass, (constraint, outside))?;
        let settled = self.compute_settled(&mut pass, (&new_state, available_space))?;
        self.report_wrapped_height(&leaves, constraint)?;
        let render_tree = build_render_tree(
            TaffyNode::new(&self.taffy, root_node_id),
            node,
            root.origin(),
        )?;
        settled.restore(&mut self.taffy)?;
        self.restore_root(root_node_id, unpinned_root)?;
        log_render_tree(&render_tree);
        self.state = Some(new_state);
        Ok(render_tree)
    }

    /// The pinned layout of `state`: its `calc()` percentages resolved and its wrapping texts as
    /// tall as the lines they are drawn with. Returns what `settle` changed.
    fn compute_settled(
        &mut self,
        pass: &mut LeafMeasure<'_>,
        (state, available_space): (
            &LayoutState,
            taffy::geometry::Size<taffy::style::AvailableSpace>,
        ),
    ) -> Result<Settled, LayoutError> {
        self.compute(pass, available_space)?;
        // A node styled with `calc(<percent>% + <px>px)` — e.g.
        // `width: calc(100% - 2rem)` — can't resolve its percent term
        // until its parent's size from this first pass is known. Patch any
        // such nodes with the now-concrete pixel value and lay out again;
        // ordinary trees (no calc()) never pay this cost.
        if resolve_pending_calcs(&mut self.taffy, state) {
            self.compute(pass, available_space)?;
        }
        let settled = pass.settle(&mut self.taffy)?;
        if !settled.is_empty() {
            self.compute(pass, available_space)?;
        }
        Ok(settled)
    }

    /// Brings the taffy tree in line with `node`: patches the last layout's tree with the
    /// difference, or builds a new one on the first pass.
    fn reconcile(
        &mut self,
        node: &StyledNode,
        measurer: &mut dyn TextMeasurer,
    ) -> Result<LayoutState, LayoutError> {
        let mut builder = TaffyTreeBuilder::new(&mut self.taffy);
        let state = if let Some(state) = &self.state {
            let patch = diff(state, node, measurer);
            apply_patch(&mut builder, patch, measurer)
        } else {
            build_layout_state(&mut builder, node, measurer)
        }?;
        keep_natural_rows(&mut self.taffy, &state)?;
        Ok(state)
    }

    /// A pinned root is laid out twice: unpinned first, whose size is what an embedder may
    /// measure it by and becomes the intrinsic size, then pinned to the host box. Returns the
    /// root's own style to restore after the pinned pass, or `None` when no axis is pinned.
    fn measure_and_pin(
        &mut self,
        pass: &mut LeafMeasure<'_>,
        (constraint, outside): (SizeConstraint, (f32, f32)),
    ) -> Result<Option<Style>, LayoutError> {
        let root_node_id = pass.root();
        self.intrinsic = None;
        if constraint.width().is_none() && constraint.height().is_none() {
            return Ok(None);
        }
        let unconstrained = taffy::geometry::Size {
            width: axis_available_space(None),
            height: axis_available_space(None),
        };
        self.compute(pass, unconstrained)?;
        let size = self
            .taffy
            .layout(root_node_id)
            .map_err(|error| LayoutError::EngineError(error.to_string()))?
            .size;
        self.intrinsic = Some(Size::new(f32_to_u32(size.width), f32_to_u32(size.height)));
        Ok(Some(self.pin_root(root_node_id, (constraint, outside))?))
    }

    /// Lays the tree of `pass` out in `available_space`, its wrapping texts measured at the
    /// width each is given.
    fn compute(
        &mut self,
        pass: &mut LeafMeasure<'_>,
        available_space: taffy::geometry::Size<taffy::style::AvailableSpace>,
    ) -> Result<(), LayoutError> {
        let available_space = pass.bounded(available_space);
        self.taffy
            .compute_layout_with_measure(
                pass.root(),
                available_space,
                |inputs, node_id, _, style| {
                    compute_leaf_layout(
                        inputs,
                        style,
                        |_, _| 0.0,
                        |known, available| pass.size_of(node_id, (known, available)),
                    )
                },
            )
            .map_err(|error| LayoutError::EngineError(error.to_string()))
    }

    /// Wrapped lines make a box taller at the width its parent gives than at its own, so the
    /// height an embedder reads is the one at that width; the width stays the unpinned one.
    fn report_wrapped_height(
        &mut self,
        leaves: &WrappedLeaves<'_>,
        constraint: SizeConstraint,
    ) -> Result<(), LayoutError> {
        let unaffected = leaves.is_empty() || constraint.height().is_some();
        let (false, Some(intrinsic)) = (unaffected, self.intrinsic) else {
            return Ok(());
        };
        let pinned = self
            .taffy
            .layout(leaves.root())
            .map_err(|error| LayoutError::EngineError(error.to_string()))?
            .size;
        self.intrinsic = Some(Size::new(intrinsic.width(), f32_to_u32(pinned.height)));
        Ok(())
    }

    /// The diff only patches nodes whose style changed, so a pinned root goes back to its own
    /// style for the next pass to start clean.
    fn restore_root(
        &mut self,
        root_node_id: NodeId,
        unpinned_root: Option<Style>,
    ) -> Result<(), LayoutError> {
        if let Some(original) = unpinned_root {
            self.taffy
                .set_style(root_node_id, original)
                .map_err(|error| LayoutError::EngineError(error.to_string()))?;
        }
        Ok(())
    }
}

/// What a pinned size leaves out of the root's box on each axis: nothing along the axis it grows
/// on, where the pin is its declared size.
fn pinned_outside(style: &ComputedStyle, growth: Option<GrowthAxis>) -> (f32, f32) {
    let (across, down) = style.outside_declared_size();
    match growth {
        Some(GrowthAxis::Width) => (0.0, down),
        Some(GrowthAxis::Height) => (across, 0.0),
        None => (across, down),
    }
}

/// Traces the rect of the render tree a layout pass built.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_render_tree(render_tree: &RenderNode) {
    tracing::trace!(
        rect = ?render_tree.rect(),
        "Calculated layout render tree"
    );
}
