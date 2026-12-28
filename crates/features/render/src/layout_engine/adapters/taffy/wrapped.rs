//! Wrapping texts: the leaves whose size depends on the width layout gives them, so taffy asks
//! for it while it lays the tree out instead of being told beforehand.
use super::reconciler::LayoutState;
use super::tree_builder::outer_dimension;
use crate::layout_engine::domain::{LayoutError, StyledNode};
use crate::styling::domain::CssLength;
use cranky_canvas::ports::text::{TextMeasurer, WrappedText};
use cranky_primitives::numeric::{f32_to_u32, f64_to_f32};
use std::collections::HashMap;
use taffy::TaffyTree;
use taffy::geometry::Size as TaffySize;
use taffy::style::{AvailableSpace, Style};
use taffy::tree::NodeId;

/// The wrapping texts of a layout tree, by taffy node.
pub(super) struct WrappedLeaves<'a> {
    by_node: HashMap<NodeId, &'a StyledNode>,
    /// The `max-width` in pixels of a root that declares no width.
    root_bound: Option<f32>,
    root: NodeId,
}

impl<'a> WrappedLeaves<'a> {
    pub(super) fn collect(state: &'a LayoutState) -> Self {
        let mut by_node = HashMap::new();
        insert_wrapping(state, &mut by_node);
        let root = state.layout.style();
        let root_bound = match (root.width(), root.max_width()) {
            (None | Some(CssLength::Auto), Some(CssLength::Pixels(bound))) => {
                Some(bound + root.outside_declared_size().0)
            }
            _ => None,
        };
        Self {
            by_node,
            root_bound,
            root: state.root_node,
        }
    }

    pub(super) const fn root(&self) -> NodeId {
        self.root
    }

    pub(super) fn is_empty(&self) -> bool {
        self.by_node.is_empty()
    }
}

/// Adds the wrapping texts of `state` and everything under it to `by_node`.
fn insert_wrapping<'a>(state: &'a LayoutState, by_node: &mut HashMap<NodeId, &'a StyledNode>) {
    let wraps = state.layout.style().wrapping().is_some();
    if wraps && matches!(state.layout, StyledNode::Text { .. }) {
        by_node.insert(state.root_node, &state.layout);
    }
    for child in &state.children {
        insert_wrapping(child, by_node);
    }
}

/// What one layout pass measures its wrapping texts with.
pub(super) struct LeafMeasure<'a> {
    leaves: &'a WrappedLeaves<'a>,
    measurer: &'a mut dyn TextMeasurer,
}

impl<'a> LeafMeasure<'a> {
    pub(super) fn new(leaves: &'a WrappedLeaves<'a>, measurer: &'a mut dyn TextMeasurer) -> Self {
        Self { leaves, measurer }
    }

    pub(super) const fn root(&self) -> NodeId {
        self.leaves.root
    }

    /// `space`, its width limited to the root's `max-width` when the tree has wrapping texts:
    /// taffy clamps the root only after sizing its content, so the texts would not wrap.
    pub(super) fn bounded(&self, space: TaffySize<AvailableSpace>) -> TaffySize<AvailableSpace> {
        match (space.width, self.leaves.root_bound) {
            (AvailableSpace::MaxContent, Some(bound)) if !self.leaves.is_empty() => TaffySize {
                width: AvailableSpace::Definite(bound),
                height: space.height,
            },
            _ => space,
        }
    }

    /// The content size taffy asks of the leaf `node_id`: zero for any that is not a wrapping
    /// text, as every other leaf has its size in its style.
    pub(super) fn size_of(
        &mut self,
        node_id: NodeId,
        (known, available): (TaffySize<Option<f32>>, TaffySize<AvailableSpace>),
    ) -> TaffySize<f32> {
        let room = match available.width {
            AvailableSpace::Definite(width) => Some(width),
            AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
        };
        let width = known.width.or(room).map(whole_pixels);
        let Some(measured) = self.measure(node_id, width) else {
            return TaffySize::ZERO;
        };
        // A text that may break anywhere can be squeezed to nothing by its siblings.
        let narrowest = known.width.is_none() && available.width == AvailableSpace::MinContent;
        TaffySize {
            width: known
                .width
                .unwrap_or(if narrowest { 0.0 } else { measured.width }),
            height: known.height.unwrap_or(measured.height),
        }
    }

    /// The size of the wrapping text at `node_id` in a box `width` wide.
    fn measure(&mut self, node_id: NodeId, width: Option<u32>) -> Option<TaffySize<f32>> {
        let Some(StyledNode::Text { text, style, .. }) = self.leaves.by_node.get(&node_id) else {
            return None;
        };
        let block = WrappedText::new(text.as_str(), style.text_font(), style.wrapping()?);
        let size = self.measurer.measure_wrapped(block, width);
        Some(TaffySize {
            width: f32::from(u16::try_from(size.width()).unwrap_or(u16::MAX)),
            height: f32::from(u16::try_from(size.height()).unwrap_or(u16::MAX)),
        })
    }

    /// Taffy rounds boxes to whole pixels after measuring them, which can leave a text a pixel
    /// wider than it was measured and so with a line less. Gives each such leaf the height of
    /// the lines it will be drawn with, and returns what to restore.
    pub(super) fn settle(&mut self, taffy: &mut TaffyTree) -> Result<Settled, LayoutError> {
        let mut originals = Vec::new();
        let leaves = self.leaves;
        for (&node_id, node) in &leaves.by_node {
            originals.extend(self.settle_leaf(taffy, (node_id, node))?);
        }
        Ok(Settled { originals })
    }

    /// Fixes the height of one leaf when it needs it, returning the style it had.
    fn settle_leaf(
        &mut self,
        taffy: &mut TaffyTree,
        (node_id, node): (NodeId, &StyledNode),
    ) -> Result<Option<(NodeId, Style)>, LayoutError> {
        let Some(height) = self.settled_height(taffy, (node_id, node))? else {
            return Ok(None);
        };
        Ok(Some((node_id, fix_height(taffy, node_id, height)?)))
    }

    /// The box height `node` needs at the width it was rounded to, when it differs from the one
    /// at the width it was measured with.
    fn settled_height(
        &mut self,
        taffy: &TaffyTree,
        (node_id, node): (NodeId, &StyledNode),
    ) -> Result<Option<u32>, LayoutError> {
        let style = node.style();
        if style.declared_height().is_some() {
            return Ok(None);
        }
        let rounded = taffy
            .layout(node_id)
            .map_err(|error| LayoutError::EngineError(error.to_string()))?;
        let insets = style.content_insets();
        let sides = f64_to_f32(insets.left() + insets.right());
        let measured = whole_pixels(taffy.unrounded_layout(node_id).size.width - sides);
        let drawn = style.content_width(f32_to_u32(rounded.size.width));
        if measured == drawn {
            return Ok(None);
        }
        let heights = self
            .measure(node_id, Some(measured))
            .zip(self.measure(node_id, Some(drawn)));
        let edges = f64_to_f32(insets.top() + insets.bottom());
        Ok(heights
            .filter(|(before, after)| before.height > after.height)
            .map(|(_, after)| f32_to_u32(after.height + edges - style.outside_declared_size().1)))
    }
}

/// Gives `node_id` a declared height of `height` and returns the style it had.
fn fix_height(taffy: &mut TaffyTree, node_id: NodeId, height: u32) -> Result<Style, LayoutError> {
    let engine = |error: taffy::TaffyError| LayoutError::EngineError(error.to_string());
    let original = taffy.style(node_id).map_err(engine)?.clone();
    let mut fixed = original.clone();
    fixed.size.height = outer_dimension(height, 0.0);
    taffy.set_style(node_id, fixed).map_err(engine)?;
    Ok(original)
}

/// The leaves `settle` gave a fixed height, with the styles they had.
pub(super) struct Settled {
    originals: Vec<(NodeId, Style)>,
}

impl Settled {
    pub(super) const fn is_empty(&self) -> bool {
        self.originals.is_empty()
    }

    /// Gives every settled leaf its own style back, for the next pass to start clean.
    pub(super) fn restore(self, taffy: &mut TaffyTree) -> Result<(), LayoutError> {
        for (node_id, style) in self.originals {
            taffy
                .set_style(node_id, style)
                .map_err(|error| LayoutError::EngineError(error.to_string()))?;
        }
        Ok(())
    }
}

/// `width` rounded down to whole pixels, so a text never takes more than it is measured in.
fn whole_pixels(width: f32) -> u32 {
    f32_to_u32(width.max(0.0).floor())
}
