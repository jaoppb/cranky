//! The tree a layout pass lays out and the box it is laid out in.
use super::styled_node::StyledNode;
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::Position;

/// The axis of a root that may outgrow its pin: a pinned size there is the root's declared size,
/// so under `box-sizing: content-box` its border and padding come on top of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrowthAxis {
    /// Across a bar on the left or right edge.
    Width,
    /// Across a bar on the top or bottom edge.
    Height,
}

/// A styled tree and the box it goes in: the origin every laid-out rect is offset by, and the
/// axes the embedder pins (an unpinned axis is measured intrinsically).
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutRoot {
    node: StyledNode,
    origin: Position,
    constraint: SizeConstraint,
    growth: Option<GrowthAxis>,
}

impl LayoutRoot {
    /// `node` laid out from `origin`, its root pinned on the axes `constraint` sets.
    #[must_use]
    pub const fn new(node: StyledNode, origin: Position, constraint: SizeConstraint) -> Self {
        Self {
            node,
            origin,
            constraint,
            growth: None,
        }
    }

    /// This root, free to outgrow its pin on `axis`.
    #[must_use]
    pub const fn growing(mut self, axis: GrowthAxis) -> Self {
        self.growth = Some(axis);
        self
    }

    #[must_use]
    pub(crate) const fn growth(&self) -> Option<GrowthAxis> {
        self.growth
    }

    /// The styled tree the root lays out.
    #[must_use]
    pub const fn node(&self) -> &StyledNode {
        &self.node
    }

    #[must_use]
    pub(crate) const fn origin(&self) -> Position {
        self.origin
    }

    #[must_use]
    pub(crate) const fn constraint(&self) -> SizeConstraint {
        self.constraint
    }
}
