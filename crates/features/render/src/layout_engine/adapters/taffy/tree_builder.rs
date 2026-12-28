//! Taffy tree upkeep and leaf sizing: the builder that frees subtrees, and the dimensions a leaf
//! gets from its padding and measured content.

use crate::layout_engine::domain::{LayoutError, StyledNode};
use crate::styling::domain::{ComputedStyle, Orientation};
use cranky_canvas::ports::text::TextMeasurer;
use cranky_primitives::geometry::Size;
use cranky_primitives::numeric::f64_to_f32;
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

/// The declared size of a box `border_box` long on an axis where `outside` of it is not part of
/// what a declared size measures (`box-sizing`).
fn declared_dimension(border_box: f32, outside: f32) -> Dimension {
    Dimension::length((border_box - outside).max(0.0))
}

/// The declared size that makes a border box `border_box` pixels long.
pub(super) fn outer_dimension(border_box: u32, outside: f32) -> Dimension {
    let length = f32::from(u16::try_from(border_box).unwrap_or(u16::MAX));
    declared_dimension(length, outside)
}

/// A leaf's intrinsic size is its content *plus* its padding and border: handing a border box
/// the bare content size would let them eat into the glyph instead of growing the box.
fn outer_length(content: u32, before: f64, after: f64) -> f32 {
    f32::from(u16::try_from(content).unwrap_or(u16::MAX)) + f64_to_f32(before + after)
}

fn apply_intrinsic(style: &mut Style, computed: &ComputedStyle, intrinsic: Size) {
    let insets = computed.content_insets();
    let (across, down) = computed.outside_declared_size();
    if computed.declared_width().is_none() {
        let width = outer_length(intrinsic.width(), insets.left(), insets.right());
        style.size.width = declared_dimension(width, across);
    }
    if computed.declared_height().is_none() {
        let height = outer_length(intrinsic.height(), insets.top(), insets.bottom());
        style.size.height = declared_dimension(height, down);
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
    // A wrapping text's size depends on the width layout gives it, so it is measured there.
    if matches!(node, StyledNode::Text { .. }) && computed.wrapping().is_some() {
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
        } => Some(measurer.measure(text.as_str(), text_style.text_font())),
        StyledNode::Progress { orientation, .. } => Some(match orientation {
            Orientation::Horizontal => Size::new(40, 8),
            Orientation::Vertical => Size::new(8, 40),
        }),
        StyledNode::Rect { .. } => Some(Size::new(10, 10)),
        StyledNode::Image { .. } => Some(Size::new(24, 24)),
    }
}

/// Sizes an embedded module's node to the `size` the module reported, on each axis its style
/// leaves unset or `auto`.
fn apply_module_size(style: &mut Style, computed: &ComputedStyle, size: Size) {
    let (across, down) = computed.outside_declared_size();
    if computed.declared_width().is_none() {
        style.size.width = outer_dimension(size.width(), across);
    }
    if computed.declared_height().is_none() {
        style.size.height = outer_dimension(size.height(), down);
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
