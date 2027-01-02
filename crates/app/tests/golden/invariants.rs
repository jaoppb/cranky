//! The layout invariants (#551) of every laid-out tree of the built-in modules.
//!
//! They hold whatever the design, and read the tree the pipeline lays out; only the rule of a box
//! that clips also reads its pixels.

use crate::case::{BAR_SIZE, Orientation};
use crate::clipping::painted_outside;
use crate::composed::Zoom;
use crate::render::Painter;
use cranky_canvas::adapters::tiny_skia::TinySkiaCanvasFactory;
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_canvas::ports::text::{Font, TextMeasurer, WrappedText};
use cranky_primitives::geometry::{Rect, Scale, Size};
use cranky_primitives::numeric::f64_to_i64;
use cranky_render::layout_engine::domain::{AlignItems, FlexDirection, RenderNode};
use cranky_render::styling::domain::DisplayMode;

/// The output popups and panels must fit in, less the bar.
const OUTPUT: (u32, u32) = (1280, 720);

/// The sides of a box, in logical pixels.
#[derive(Debug, Clone, Copy)]
struct Edges {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Edges {
    fn from_rect(rect: Rect) -> Self {
        let (left, top) = (f64::from(rect.x()), f64::from(rect.y()));
        Self {
            left,
            top,
            right: left + f64::from(rect.size().width()),
            bottom: top + f64::from(rect.size().height()),
        }
    }

    /// The content box of `node`: its box less its border and padding.
    fn content_of(node: &RenderNode) -> Self {
        let outer = Self::from_rect(node.rect());
        let insets = node.style().content_insets();
        Self {
            left: outer.left + insets.left(),
            top: outer.top + insets.top(),
            right: outer.right - insets.right(),
            bottom: outer.bottom - insets.bottom(),
        }
    }

    /// Where the children of `node` must be: its content box, or for a box that clips, that box
    /// down to the end of everything it scrolls.
    fn room_of(node: &RenderNode) -> Self {
        let content = Self::content_of(node);
        let hidden = node.hidden_below().unwrap_or(0).max(0);
        Self {
            bottom: content.bottom + f64::from(hidden),
            ..content
        }
    }

    fn holds(self, inner: Self) -> bool {
        inner.left >= self.left
            && inner.top >= self.top
            && inner.right <= self.right
            && inner.bottom <= self.bottom
    }
}

/// A node as a message names it.
fn named(node: &RenderNode) -> String {
    match node {
        RenderNode::Flex { .. } => "flex".to_owned(),
        RenderNode::Grid { .. } => "grid".to_owned(),
        RenderNode::Text { text, .. } => format!("text {:?}", text.as_str()),
        RenderNode::Progress { .. } => "progress".to_owned(),
        RenderNode::Rect { .. } => "rect".to_owned(),
        RenderNode::Image { .. } => "image".to_owned(),
        RenderNode::Module { key, .. } => format!("module {}", key.name().as_str()),
    }
}

/// The children layout gives a box to: a `display: none` subtree is not checked.
fn visible(node: &RenderNode) -> Vec<&RenderNode> {
    node.children()
        .iter()
        .filter(|child| child.style().display() != Some(DisplayMode::None))
        .collect()
}

/// A node, its visible children and the name messages give it.
struct Parent<'a> {
    node: &'a RenderNode,
    children: Vec<&'a RenderNode>,
    label: &'a str,
}

/// The lowest and highest centre of `children` across `direction`, each doubled so that half
/// pixels stay whole.
fn centre_range(children: &[&RenderNode], direction: FlexDirection) -> (f64, f64) {
    children
        .iter()
        .map(|child| {
            let edges = Edges::from_rect(child.rect());
            match direction {
                FlexDirection::Row => edges.top + edges.bottom,
                FlexDirection::Column => edges.left + edges.right,
            }
        })
        .fold((f64::MAX, f64::MIN), |(low, high), centre| {
            (low.min(centre), high.max(centre))
        })
}

/// Walks trees laid out at one scale and keeps what breaks containment, alignment or text fit.
pub(crate) struct Inspector {
    canvases: TinySkiaCanvasFactory,
    scale: Scale,
    found: Vec<String>,
}

impl Inspector {
    pub(crate) fn new(painter: &Painter, zoom: Zoom) -> Self {
        Self {
            canvases: painter.canvases(),
            scale: zoom.scale(),
            found: Vec::new(),
        }
    }

    /// Checks `tree` and everything under it, naming its nodes from `label`.
    pub(crate) fn inspect(&mut self, tree: &RenderNode, label: &str) {
        let paint = (&mut self.canvases, self.scale);
        self.found.extend(painted_outside(tree, paint, label));
        self.walk(tree, label);
    }

    fn walk(&mut self, tree: &RenderNode, label: &str) {
        self.text_fit(tree, label);
        let parent = Parent {
            node: tree,
            children: visible(tree),
            label,
        };
        self.containment(&parent);
        self.alignment(&parent);
        for (index, child) in parent.children.into_iter().enumerate() {
            self.walk(child, &format!("{label}/{}[{index}]", named(child)));
        }
    }

    pub(crate) fn into_found(self) -> Vec<String> {
        self.found
    }

    fn containment(&mut self, parent: &Parent<'_>) {
        let Parent {
            node,
            children,
            label,
        } = parent;
        let room = Edges::room_of(node);
        let outside = children
            .iter()
            .filter(|child| !room.holds(Edges::from_rect(child.rect())))
            .map(|child| {
                format!(
                    "containment: {label}: {} at {:?} leaves the content box of {:?}",
                    named(child),
                    child.rect(),
                    node.rect()
                )
            });
        self.found.extend(outside);
    }

    /// The centres of a centred flex container's children differ by one physical pixel at most.
    fn alignment(&mut self, parent: &Parent<'_>) {
        let Parent {
            node,
            children,
            label,
        } = parent;
        let centring = node.style().align_items() == Some(AlignItems::Center);
        if !centring || !matches!(node, RenderNode::Flex { .. }) {
            return;
        }
        let direction = node.style().flex_direction().unwrap_or_default();
        let (low, high) = centre_range(children, direction);
        if (high - low) * f64::from(self.scale.value()) > 2.0 {
            self.found.push(format!(
                "alignment: {label}: the {direction:?} centres of its children differ by {} logical pixels",
                (high - low) / 2.0
            ));
        }
    }

    /// A text measures no larger than the content box it is drawn in, wrapped at its width when its
    /// style wraps.
    fn text_fit(&mut self, node: &RenderNode, label: &str) {
        let RenderNode::Text { text, style, .. } = node else {
            return;
        };
        let font = style.text_font();
        let content = Edges::content_of(node);
        let (width, height) = (content.right - content.left, content.bottom - content.top);
        let mut shaper = self
            .canvases
            .create_text_measurer(self.scale, Font::fallback());
        let measured = match style.wrapping() {
            Some(limit) => {
                let block = WrappedText::new(text.as_str(), font, limit);
                shaper.measure_wrapped(block, u32::try_from(f64_to_i64(width)).ok())
            }
            None => shaper.measure(text.as_str(), font),
        };
        if f64::from(measured.width()) > width || f64::from(measured.height()) > height {
            self.found.push(format!(
                "text fit: {label}: measures {}x{} in a box of {width}x{height}",
                measured.width(),
                measured.height()
            ));
        }
    }
}

/// A bar module's root is no thicker than the bar.
pub(crate) fn bar_cross(size: Size, orientation: Orientation) -> Option<String> {
    let cross = match orientation {
        Orientation::Horizontal => size.height(),
        Orientation::Vertical => size.width(),
    };
    (cross > BAR_SIZE)
        .then(|| format!("containment: the root is {cross}px across a bar {BAR_SIZE}px thick"))
}

/// An embedded module is no larger than the frame its parent placed it in.
pub(crate) fn in_frame(name: &str, drawn: Size, frame: Size) -> Option<String> {
    (drawn.width() > frame.width() || drawn.height() > frame.height()).then(|| {
        format!(
            "containment: module {name} is {}x{} in a frame of {}x{}",
            drawn.width(),
            drawn.height(),
            frame.width(),
            frame.height()
        )
    })
}

/// A popup or panel fits the reference output beside the bar.
pub(crate) fn output_fit(size: Size, orientation: Orientation) -> Option<String> {
    let (width, height) = OUTPUT;
    let (width, height) = match orientation {
        Orientation::Horizontal => (width, height.saturating_sub(BAR_SIZE)),
        Orientation::Vertical => (width.saturating_sub(BAR_SIZE), height),
    };
    (size.width() > width || size.height() > height).then(|| {
        format!(
            "fit: {}x{} is larger than the {width}x{height} beside the bar",
            size.width(),
            size.height()
        )
    })
}
