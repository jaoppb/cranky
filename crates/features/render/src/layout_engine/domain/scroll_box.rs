//! Boxes that clip or scroll their content: a flex or grid container with `overflow-y`. Its
//! children are painted and hit inside its content box only, and scrolling moves them up within
//! it.
use super::render_node::RenderNode;
use crate::styling::domain::OverflowY;
use crate::vdom::domain::{NodePath, NodeRef, resolve_segment};
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::numeric::f64_to_i64;

/// Whether `pos` is inside `rect`: its left and top edges are in, its right and bottom ones out.
pub(super) fn contains(rect: Rect, pos: Position) -> bool {
    let right = far_edge(rect.x(), rect.width());
    let bottom = far_edge(rect.y(), rect.height());
    pos.x() >= rect.x() && pos.x() < right && pos.y() >= rect.y() && pos.y() < bottom
}

/// Whether `first` and `second` share at least a pixel.
pub(super) fn overlaps(first: Rect, second: Rect) -> bool {
    first.x() < far_edge(second.x(), second.width())
        && second.x() < far_edge(first.x(), first.width())
        && first.y() < far_edge(second.y(), second.height())
        && second.y() < far_edge(first.y(), first.height())
}

fn far_edge(near: i32, length: u32) -> i32 {
    near.saturating_add(i32::try_from(length).unwrap_or(i32::MAX))
}

/// A length of the style as whole pixels.
fn whole(length: f64) -> i32 {
    i32::try_from(f64_to_i64(length.round())).unwrap_or(0)
}

impl RenderNode {
    /// The content box this node paints and hit-tests its children inside, when `overflow-y`
    /// makes it a clipping box.
    #[must_use]
    pub fn clip_box(&self) -> Option<Rect> {
        self.overflow_y()?;
        let (rect, insets) = (self.rect(), self.style().content_insets());
        let left = whole(insets.left().max(0.0));
        let top = whole(insets.top().max(0.0));
        let across = left.saturating_add(whole(insets.right().max(0.0)));
        let down = top.saturating_add(whole(insets.bottom().max(0.0)));
        let origin = Position::new(rect.x().saturating_add(left), rect.y().saturating_add(top));
        let size = Size::new(
            rect.width().saturating_sub(across.unsigned_abs()),
            rect.height().saturating_sub(down.unsigned_abs()),
        );
        Some(Rect::new(origin, size))
    }

    /// Whether the pointer can scroll this node's content.
    #[must_use]
    pub fn is_scroll_box(&self) -> bool {
        self.overflow_y() == Some(OverflowY::Scroll)
    }

    const fn overflow_y(&self) -> Option<OverflowY> {
        match self {
            Self::Flex { style, .. } | Self::Grid { style, .. } => style.overflow_y(),
            _ => None,
        }
    }

    /// How far the lowest child, margin included, ends below the content box of this clipping
    /// box as its children are placed now: negative when all of them end above its bottom edge,
    /// `None` when the node clips nothing or has no children.
    #[must_use]
    pub fn hidden_below(&self) -> Option<i32> {
        let area = self.clip_box()?;
        let lowest = self.children().iter().map(margin_bottom_edge).max()?;
        Some(lowest.saturating_sub(far_edge(area.y(), area.height())))
    }

    /// Moves every descendant of this node up by `distance` pixels, down when negative.
    pub fn scroll_content(&mut self, distance: i32) {
        for child in self.children_mut() {
            child.move_up(distance);
        }
    }

    /// The scrolling box `node_ref` names in the tree below this root, to scroll it: `None` when
    /// nothing is there any more, it does not scroll, or it is a box with another `key`.
    pub fn scroll_box_mut(&mut self, node_ref: &NodeRef) -> Option<&mut Self> {
        let path = self.resolve(node_ref)?;
        let keyed = node_ref.relative_path().is_root() && !node_ref.anchor().is_empty();
        let node = path
            .as_slice()
            .iter()
            .try_fold(self, |node, &index| node.children_mut().get_mut(index))?;
        (node.is_scroll_box() && node.node_key().is_some() == keyed).then_some(node)
    }

    fn resolve(&self, node_ref: &NodeRef) -> Option<NodePath> {
        let mut node = self;
        let mut path = NodePath::root_in(node_ref.relative_path().surface());
        for segment in node_ref.anchor() {
            (node, path) = resolve_segment(node, path, segment)?;
        }
        Some(path.extend(node_ref.relative_path()))
    }

    fn move_up(&mut self, distance: i32) {
        let rect = self.rect_mut();
        let origin = Position::new(rect.x(), rect.y().saturating_sub(distance));
        *rect = Rect::new(origin, Size::new(rect.width(), rect.height()));
        self.scroll_content(distance);
    }

    fn children_mut(&mut self) -> &mut [Self] {
        match self {
            Self::Flex { children, .. } | Self::Grid { children, .. } => children,
            _ => &mut [],
        }
    }

    const fn rect_mut(&mut self) -> &mut Rect {
        match self {
            Self::Flex { rect, .. }
            | Self::Grid { rect, .. }
            | Self::Text { rect, .. }
            | Self::Progress { rect, .. }
            | Self::Rect { rect, .. }
            | Self::Image { rect, .. }
            | Self::Module { rect, .. } => rect,
        }
    }
}

/// Where `node`'s box and its bottom margin end.
fn margin_bottom_edge(node: &RenderNode) -> i32 {
    let rect = node.rect();
    let margin = node
        .style()
        .margin()
        .map_or(0, |margin| whole(margin.bottom()));
    far_edge(rect.y(), rect.height()).saturating_add(margin)
}
