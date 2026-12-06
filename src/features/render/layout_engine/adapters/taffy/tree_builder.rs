//! Taffy tree upkeep and leaf sizing: the builder that frees subtrees, and the dimensions a leaf
//! gets from its padding and measured content.

use crate::features::render::layout_engine::domain::{LayoutError, StyledNode};
use crate::features::render::styling::domain::{ComputedStyle, Orientation};
use crate::shared::canvas::ports::text::TextFont;
use crate::shared::canvas::ports::text::TextMeasurer;
use crate::shared::primitives::geometry::Size;
use crate::shared::primitives::numeric::f64_to_f32;
use taffy::TaffyTree;
use taffy::style::{Dimension, Style};
use taffy::tree::NodeId;

pub(super) struct TaffyTreeBuilder<'a> {
    taffy: &'a mut TaffyTree,
}

impl<'a> TaffyTreeBuilder<'a> {
    pub(crate) const fn new(taffy: &'a mut TaffyTree) -> Self {
        Self { taffy }
    }

    pub(super) fn add_leaf(&mut self, style: Style) -> Result<NodeId, LayoutError> {
        self.taffy
            .new_leaf(style)
            .map_err(|error| LayoutError::EngineError(error.to_string()))
    }

    pub(super) fn add_node(
        &mut self,
        style: Style,
        children: &[NodeId],
    ) -> Result<NodeId, LayoutError> {
        self.taffy
            .new_with_children(style, children)
            .map_err(|error| LayoutError::EngineError(error.to_string()))
    }

    pub(super) fn set_style(&mut self, node_id: NodeId, style: Style) -> Result<(), LayoutError> {
        self.taffy
            .set_style(node_id, style)
            .map_err(|error| LayoutError::EngineError(error.to_string()))
    }

    pub(super) fn set_children(
        &mut self,
        node_id: NodeId,
        children: &[NodeId],
    ) -> Result<(), LayoutError> {
        self.taffy
            .set_children(node_id, children)
            .map_err(|error| LayoutError::EngineError(error.to_string()))
    }

    /// Frees `node_id` and everything under it.
    ///
    /// `node_id` **must** still be live. Both taffy calls below index their
    /// `SlotMap` directly (`children` -> `self.children[key]`, `remove` ->
    /// `self.parents[key]`) and panic on a freed key rather than returning
    /// `Err`, so the `unwrap_or_default` fallback catches nothing. Taffy
    /// exposes no way to test a key, which is why callers must never retain
    /// a freed `NodeId` in their own bookkeeping.
    pub(super) fn remove_recursive(&mut self, node_id: NodeId) {
        for child in self.taffy.children(node_id).unwrap_or_default() {
            self.remove_recursive(child);
        }
        let _ = self.taffy.remove(node_id);
    }
}

pub(super) fn size_to_dimension(val: u32) -> Dimension {
    Dimension::length(f32::from(u16::try_from(val).unwrap_or(u16::MAX)))
}

/// A leaf's intrinsic size is its content *plus* its padding. Taffy sizes
/// boxes border-box, so handing it the bare content size would let padding
/// eat into the glyph instead of growing the box.
fn padded_dimension(content: u32, before: f64, after: f64) -> Dimension {
    let padding = f64_to_f32(before.max(0.0) + after.max(0.0));
    let content = f32::from(u16::try_from(content).unwrap_or(u16::MAX));
    Dimension::length(content + padding)
}

fn apply_intrinsic(style: &mut Style, computed: &ComputedStyle, intrinsic: Size) {
    let pad = computed.padding();
    if computed.width().is_none() {
        style.size.width = pad.map_or_else(
            || size_to_dimension(intrinsic.width()),
            |padding| padded_dimension(intrinsic.width(), padding.left(), padding.right()),
        );
    }
    if computed.height().is_none() {
        style.size.height = pad.map_or_else(
            || size_to_dimension(intrinsic.height()),
            |padding| padded_dimension(intrinsic.height(), padding.top(), padding.bottom()),
        );
    }
}

pub(super) fn apply_node_dimensions(
    style: &mut Style,
    node: &StyledNode,
    measurer: &mut dyn TextMeasurer,
) {
    let computed = node.style();
    // A module's reported size is the child's own outer box, so the
    // embed node's padding is not added on top of it.
    if let StyledNode::Module { key, .. } = node {
        if let Some(size) = measurer.measure_module(key) {
            apply_module_size(style, computed, size);
        }
        return;
    }
    if let Some(intrinsic) = leaf_intrinsic_size(node, measurer) {
        apply_intrinsic(style, computed, intrinsic);
    }
}

/// The content size of a leaf before padding: its measured text, or the default size of a
/// progress bar, rect or image. Containers have none; a module never gets here, as
/// `apply_node_dimensions` sizes it from its report, and is listed only to keep the match
/// exhaustive.
fn leaf_intrinsic_size(node: &StyledNode, measurer: &mut dyn TextMeasurer) -> Option<Size> {
    match node {
        StyledNode::Flex { .. } | StyledNode::Grid { .. } | StyledNode::Module { .. } => None,
        StyledNode::Text {
            text,
            style: text_style,
            ..
        } => Some(measurer.measure(
            text.as_str(),
            TextFont::new(text_style.font_family(), text_style.font_size()),
        )),
        StyledNode::Progress { orientation, .. } => Some(match orientation {
            Orientation::Horizontal => Size::new(40, 8),
            Orientation::Vertical => Size::new(8, 40),
        }),
        StyledNode::Rect { .. } => Some(Size::new(10, 10)),
        StyledNode::Image { .. } => Some(Size::new(24, 24)),
    }
}

/// Sizes an embedded module's node to the `size` the module reported, on each axis its style
/// leaves unset.
fn apply_module_size(style: &mut Style, computed: &ComputedStyle, size: Size) {
    if computed.width().is_none() {
        style.size.width = size_to_dimension(size.width());
    }
    if computed.height().is_none() {
        style.size.height = size_to_dimension(size.height());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_recursive_frees_the_node_and_its_whole_subtree() {
        let mut taffy = TaffyTree::new();
        let mut builder = TaffyTreeBuilder::new(&mut taffy);
        let grandchild = builder.add_leaf(Style::default()).unwrap();
        let child = builder.add_node(Style::default(), &[grandchild]).unwrap();
        let sibling = builder.add_leaf(Style::default()).unwrap();
        let root = builder
            .add_node(Style::default(), &[child, sibling])
            .unwrap();
        let kept = builder.add_node(Style::default(), &[]).unwrap();

        builder.remove_recursive(root);

        assert_eq!(taffy.total_node_count(), 1);
        assert_eq!(taffy.children(kept).unwrap(), Vec::<NodeId>::new());
    }
}
