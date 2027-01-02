//! The pixel invariant of a box that scrolls or clips (#732).
//!
//! Its content paints nothing outside it: a tree is painted as it is and again with one box
//! emptied, and the two must be the same everywhere but inside that box.

use cranky_canvas::adapters::tiny_skia::TinySkiaCanvasFactory;
use cranky_module_runtime::domain::paint_floating;
use cranky_primitives::geometry::{Rect, Scale};
use cranky_render::layout_engine::domain::RenderNode;

/// The way to a node from its root: the index of a child at each level.
pub(crate) type Route = Vec<usize>;

/// An image's pixels, and the part of it a box covers, in physical pixels.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Window {
    width: u32,
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Window {
    /// The window of `area` in an image `width` pixels wide, whose first pixel is at the corner
    /// of `root`, at `scale`.
    pub(crate) fn new((root, area): (Rect, Rect), (width, scale): (u32, Scale)) -> Self {
        let scale = f64::from(scale.value());
        let left = (f64::from(area.x()) - f64::from(root.x())) * scale;
        let top = (f64::from(area.y()) - f64::from(root.y())) * scale;
        Self {
            width,
            left,
            top,
            right: f64::mul_add(f64::from(area.width()), scale, left),
            bottom: f64::mul_add(f64::from(area.height()), scale, top),
        }
    }

    /// Whether no part of the pixel at `index` lies in the window.
    fn excludes(self, index: u32) -> bool {
        let column = f64::from(index.checked_rem(self.width).unwrap_or(0));
        let row = f64::from(index.checked_div(self.width).unwrap_or(0));
        column + 1.0 <= self.left
            || column >= self.right
            || row + 1.0 <= self.top
            || row >= self.bottom
    }

    /// How many pixels outside the window differ between two images of four bytes a pixel.
    pub(crate) fn changed_outside(self, first: &[u8], second: &[u8]) -> usize {
        let pairs = first
            .as_chunks::<4>()
            .0
            .iter()
            .zip(second.as_chunks::<4>().0);
        (0_u32..)
            .zip(pairs)
            .filter(|&(index, (one, other))| self.excludes(index) && one != other)
            .count()
    }
}

/// The routes to the boxes under `node` that clip and have children.
pub(crate) fn clipping_boxes(node: &RenderNode) -> Vec<Route> {
    let here = (node.clip_box().is_some() && !node.children().is_empty()).then(Route::new);
    let below = node
        .children()
        .iter()
        .enumerate()
        .flat_map(|(index, child)| {
            clipping_boxes(child).into_iter().map(move |mut route| {
                route.insert(0, index);
                route
            })
        });
    here.into_iter().chain(below).collect()
}

/// `tree` with the box at `route` emptied, laid out as before.
pub(crate) fn emptied(tree: &RenderNode, route: &[usize]) -> RenderNode {
    let mut variant = tree.clone();
    if let Some(children) = children_at(&mut variant, route) {
        children.clear();
    }
    variant
}

fn children_at<'a>(node: &'a mut RenderNode, route: &[usize]) -> Option<&'a mut Vec<RenderNode>> {
    let (RenderNode::Flex { children, .. } | RenderNode::Grid { children, .. }) = node else {
        return None;
    };
    match route.split_first() {
        Some((&index, rest)) => children_at(children.get_mut(index)?, rest),
        None => Some(children),
    }
}

/// What each clipping box of `tree` paints outside itself, naming the tree `label`.
pub(crate) fn painted_outside(
    tree: &RenderNode,
    (canvases, scale): (&mut TinySkiaCanvasFactory, Scale),
    label: &str,
) -> Vec<String> {
    let routes = clipping_boxes(tree);
    if routes.is_empty() {
        return Vec::new();
    }
    let Some((full, _)) = paint_floating(tree, canvases, scale) else {
        return Vec::new();
    };
    routes
        .iter()
        .filter_map(|route| {
            let area = node_at(tree, route)?.clip_box()?;
            let (bare, _) = paint_floating(&emptied(tree, route), canvases, scale)?;
            let window = Window::new((tree.rect(), area), (full.size().width(), scale));
            let changed = window.changed_outside(full.data(), bare.data());
            (changed > 0).then(|| {
                format!("clipping: {label}: the box at {route:?} paints {changed} pixels outside {area:?}")
            })
        })
        .collect()
}

fn node_at<'a>(tree: &'a RenderNode, route: &[usize]) -> Option<&'a RenderNode> {
    route
        .iter()
        .try_fold(tree, |node, &index| node.children().get(index))
}
