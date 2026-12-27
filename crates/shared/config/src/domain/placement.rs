//! Where a surface sits on its output and how large it is: an anchor and two extents, the form
//! both `[surface.<name>]` and the older `[bar.<name>]` resolve to.
use cranky_primitives::{Edge, Orientation};
use serde::Deserialize;

use super::bar_types::{BarAlign, BarLength, BarSize};

/// The point of its output a surface is anchored to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    /// The top left corner.
    TopLeft,
    /// The middle of the top edge; the default.
    #[default]
    Top,
    /// The top right corner.
    TopRight,
    /// The middle of the left edge.
    Left,
    /// The middle of the output, touching no edge.
    Center,
    /// The middle of the right edge.
    Right,
    /// The bottom left corner.
    BottomLeft,
    /// The middle of the bottom edge.
    Bottom,
    /// The bottom right corner.
    BottomRight,
}

impl Anchor {
    /// The anchor as the configuration and a script spell it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::Top => "top",
            Self::TopRight => "top_right",
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::BottomLeft => "bottom_left",
            Self::Bottom => "bottom",
            Self::BottomRight => "bottom_right",
        }
    }

    /// The top or bottom edge the anchor touches, if any.
    #[must_use]
    pub const fn top_or_bottom(self) -> Option<Edge> {
        match self {
            Self::TopLeft | Self::Top | Self::TopRight => Some(Edge::Top),
            Self::BottomLeft | Self::Bottom | Self::BottomRight => Some(Edge::Bottom),
            Self::Left | Self::Center | Self::Right => None,
        }
    }

    /// The left or right edge the anchor touches, if any.
    #[must_use]
    pub const fn left_or_right(self) -> Option<Edge> {
        match self {
            Self::TopLeft | Self::Left | Self::BottomLeft => Some(Edge::Left),
            Self::TopRight | Self::Right | Self::BottomRight => Some(Edge::Right),
            Self::Top | Self::Center | Self::Bottom => None,
        }
    }

    /// Where a surface on `edge`, placed `align` along it, is anchored.
    const fn along(edge: Edge, align: BarAlign) -> Self {
        let [start, middle, end] = match edge {
            Edge::Top => [Self::TopLeft, Self::Top, Self::TopRight],
            Edge::Bottom => [Self::BottomLeft, Self::Bottom, Self::BottomRight],
            Edge::Left => [Self::TopLeft, Self::Left, Self::BottomLeft],
            Edge::Right => [Self::TopRight, Self::Right, Self::BottomRight],
        };
        match align {
            BarAlign::Start => start,
            BarAlign::Center => middle,
            BarAlign::End => end,
        }
    }
}

/// The size of a surface along one axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Extent {
    /// A fixed number of logical pixels, at least 1.
    Pixels(u32),
    /// The whole axis, anchoring both of its ends.
    Fill,
    /// A percentage of the output, 1 to 100.
    Percent(f32),
    /// Follows the content.
    Auto,
}

impl From<BarSize> for Extent {
    fn from(size: BarSize) -> Self {
        match size {
            BarSize::Pixels(pixels) => Self::Pixels(pixels),
            BarSize::Auto => Self::Auto,
        }
    }
}

impl From<BarLength> for Extent {
    fn from(length: BarLength) -> Self {
        match length {
            BarLength::Fill => Self::Fill,
            BarLength::Pixels(pixels) => Self::Pixels(pixels),
            BarLength::Percent(percent) => Self::Percent(percent),
        }
    }
}

/// The width and height of a surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extents {
    width: Extent,
    height: Extent,
}

impl Extents {
    /// `width` by `height`.
    #[must_use]
    pub const fn new(width: Extent, height: Extent) -> Self {
        Self { width, height }
    }

    /// The extent from left to right.
    #[must_use]
    pub const fn width(&self) -> Extent {
        self.width
    }

    /// The extent from top to bottom.
    #[must_use]
    pub const fn height(&self) -> Extent {
        self.height
    }

    /// The extent along a surface that runs `orientation`.
    #[must_use]
    pub const fn along(&self, orientation: Orientation) -> Extent {
        match orientation {
            Orientation::Horizontal => self.width,
            Orientation::Vertical => self.height,
        }
    }

    /// The extent across a surface that runs `orientation`: its thickness.
    #[must_use]
    pub const fn across(&self, orientation: Orientation) -> Extent {
        match orientation {
            Orientation::Horizontal => self.height,
            Orientation::Vertical => self.width,
        }
    }

    /// The way a surface of these extents runs: the `auto` axis is its thickness; else a
    /// `"fill"` or percentage axis is its length; else the longer pixel side is. A tie is
    /// horizontal.
    #[must_use]
    pub const fn shape(&self) -> Orientation {
        let vertical = match (self.width, self.height) {
            (Extent::Auto, _) | (Extent::Pixels(_), Extent::Fill | Extent::Percent(_)) => true,
            (Extent::Pixels(width), Extent::Pixels(height)) => height > width,
            _ => false,
        };
        if vertical {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        }
    }
}

/// An anchor, the two extents, and the edge a corner surface was told it belongs to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    anchor: Anchor,
    extents: Extents,
    corner_edge: Option<Edge>,
    /// The `align` of a bar table, which only shows once a rule shortens a filled bar.
    bar_align: BarAlign,
}

impl Default for Placement {
    /// A bar's: the top edge, filled, 30 pixels thick.
    fn default() -> Self {
        Self::new(
            Anchor::Top,
            Extents::new(Extent::Fill, Extent::Pixels(BarSize::default_pixels())),
        )
    }
}

impl Placement {
    /// A surface at `anchor` of `extents`, its edge taken from its shape.
    #[must_use]
    pub const fn new(anchor: Anchor, extents: Extents) -> Self {
        Self {
            anchor,
            extents,
            corner_edge: None,
            bar_align: BarAlign::Center,
        }
    }

    /// This placement with `edge` as the edge of its corner, over what its shape says.
    #[must_use]
    pub const fn with_corner_edge(mut self, edge: Option<Edge>) -> Self {
        self.corner_edge = edge;
        self
    }

    /// The placement of a bar on `edge`, `size` thick, `length` long and aligned at `align`.
    #[must_use]
    pub fn of_bar(edge: Edge, (size, length): (BarSize, BarLength), align: BarAlign) -> Self {
        let anchor = match length {
            BarLength::Fill => Anchor::along(edge, BarAlign::Center),
            _ => Anchor::along(edge, align),
        };
        let extents = match edge.orientation() {
            Orientation::Horizontal => Extents::new(length.into(), size.into()),
            Orientation::Vertical => Extents::new(size.into(), length.into()),
        };
        let mut placement = Self::new(anchor, extents);
        placement.bar_align = align;
        if placement.edge() != edge {
            placement.corner_edge = Some(edge);
        }
        placement
    }

    /// The anchor.
    #[must_use]
    pub const fn anchor(&self) -> Anchor {
        self.anchor
    }

    /// The width and height.
    #[must_use]
    pub const fn extents(&self) -> Extents {
        self.extents
    }

    /// The edge a corner surface was told it belongs to, over its shape.
    #[must_use]
    pub const fn corner_edge(&self) -> Option<Edge> {
        self.corner_edge
    }

    /// Whether `corner_edge`, when set, names one of the two edges of a corner anchor.
    #[must_use]
    pub fn corner_edge_fits(&self) -> bool {
        let sides = (self.anchor.top_or_bottom(), self.anchor.left_or_right());
        self.corner_edge.is_none_or(
            |edge| matches!(sides, (Some(first), Some(second)) if first == edge || second == edge),
        )
    }

    /// The edge the surface belongs to: its anchor's, or at a corner the one its `edge` key or
    /// its shape picks. `None` at the centre.
    #[must_use]
    pub fn touching_edge(&self) -> Option<Edge> {
        match (self.anchor.top_or_bottom(), self.anchor.left_or_right()) {
            (Some(horizontal), Some(vertical)) => Some(self.corner(horizontal, vertical)),
            (horizontal, vertical) => horizontal.or(vertical),
        }
    }

    /// Which of the two edges of a corner the surface belongs to.
    fn corner(&self, top_or_bottom: Edge, left_or_right: Edge) -> Edge {
        let shaped = match self.extents.shape() {
            Orientation::Horizontal => top_or_bottom,
            Orientation::Vertical => left_or_right,
        };
        self.corner_edge
            .filter(|edge| *edge == top_or_bottom || *edge == left_or_right)
            .unwrap_or(shaped)
    }

    /// The edge popups and slides are worked out from: the touching one, the top at the centre.
    #[must_use]
    pub fn edge(&self) -> Edge {
        self.touching_edge().unwrap_or(Edge::Top)
    }

    /// The way the surface runs: along its edge, or as it is shaped at the centre.
    #[must_use]
    pub fn orientation(&self) -> Orientation {
        self.touching_edge()
            .map_or_else(|| self.extents.shape(), Edge::orientation)
    }

    /// The extent across the surface: its thickness.
    #[must_use]
    pub fn across(&self) -> Extent {
        self.extents.across(self.orientation())
    }

    /// The thickness as a bar's `size`: `auto` for any that is not a number of pixels.
    #[must_use]
    pub fn bar_size(&self) -> BarSize {
        match self.across() {
            Extent::Pixels(pixels) => BarSize::Pixels(pixels),
            Extent::Fill | Extent::Percent(_) | Extent::Auto => BarSize::Auto,
        }
    }

    /// The extent along the surface as a bar's `length`; `auto` reads as `fill`.
    #[must_use]
    pub fn bar_length(&self) -> BarLength {
        match self.extents.along(self.orientation()) {
            Extent::Pixels(pixels) => BarLength::Pixels(pixels),
            Extent::Percent(percent) => BarLength::Percent(percent),
            Extent::Fill | Extent::Auto => BarLength::Fill,
        }
    }

    /// Where a surface shorter than its edge sits along it, as a bar's `align`.
    #[must_use]
    pub fn bar_align(&self) -> BarAlign {
        let along = match self.orientation() {
            Orientation::Horizontal => self.anchor.left_or_right(),
            Orientation::Vertical => self.anchor.top_or_bottom(),
        };
        match along {
            Some(Edge::Left | Edge::Top) => BarAlign::Start,
            Some(Edge::Right | Edge::Bottom) => BarAlign::End,
            None if self.bar_length() == BarLength::Fill => self.bar_align,
            None => BarAlign::Center,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(anchor: Anchor, width: Extent, height: Extent) -> Placement {
        Placement::new(anchor, Extents::new(width, height))
    }

    const WIDE: Extent = Extent::Pixels(600);
    const THIN: Extent = Extent::Pixels(40);

    #[test]
    fn a_corner_takes_its_edge_from_its_shape() {
        let cases = [
            (THIN, WIDE, Edge::Left),
            (WIDE, THIN, Edge::Top),
            (THIN, THIN, Edge::Top),
            (Extent::Auto, WIDE, Edge::Left),
            (Extent::Auto, THIN, Edge::Left),
            (Extent::Pixels(360), Extent::Auto, Edge::Top),
            (THIN, Extent::Percent(60.0), Edge::Left),
            (Extent::Percent(60.0), THIN, Edge::Top),
            (THIN, Extent::Fill, Edge::Left),
            (Extent::Fill, Extent::Percent(60.0), Edge::Top),
        ];
        for (width, height, edge) in cases {
            let corner = placed(Anchor::TopLeft, width, height);
            assert_eq!(corner.edge(), edge, "{width:?} x {height:?}");
        }
    }

    #[test]
    fn the_edge_key_overrides_the_shape_of_a_corner_only() {
        let corner = placed(Anchor::BottomRight, WIDE, THIN).with_corner_edge(Some(Edge::Right));
        assert_eq!(corner.edge(), Edge::Right);
        assert!(corner.corner_edge_fits());
        let other = placed(Anchor::BottomRight, WIDE, THIN).with_corner_edge(Some(Edge::Left));
        assert!(!other.corner_edge_fits());
        let edge = placed(Anchor::Top, WIDE, THIN).with_corner_edge(Some(Edge::Top));
        assert!(!edge.corner_edge_fits());
    }

    #[test]
    fn an_edge_anchor_is_its_own_edge_whatever_the_shape() {
        assert_eq!(placed(Anchor::Top, THIN, WIDE).edge(), Edge::Top);
        assert_eq!(placed(Anchor::Left, WIDE, THIN).edge(), Edge::Left);
    }

    #[test]
    fn the_centre_touches_no_edge_and_runs_as_it_is_shaped() {
        let tall = placed(Anchor::Center, THIN, WIDE);
        assert_eq!(tall.touching_edge(), None);
        assert_eq!(tall.edge(), Edge::Top);
        assert_eq!(tall.orientation(), Orientation::Vertical);
    }

    /// Every bar table reads back as the bar it was written as, so rules compose on it.
    #[test]
    fn a_bar_reads_back_its_own_keys() {
        let edges = [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left];
        let aligns = [BarAlign::Start, BarAlign::Center, BarAlign::End];
        let cases = edges
            .into_iter()
            .flat_map(|edge| aligns.map(|align| (edge, align)));
        for (edge, align) in cases {
            reads_back(edge, align);
        }
    }

    /// Checks every size and length of a bar on `edge` at `align`.
    fn reads_back(edge: Edge, align: BarAlign) {
        let sizes = [BarSize::Pixels(30), BarSize::Pixels(900), BarSize::Auto];
        let lengths = [
            BarLength::Fill,
            BarLength::Pixels(600),
            BarLength::Percent(60.0),
        ];
        for (size, length) in sizes
            .into_iter()
            .flat_map(|size| lengths.map(|length| (size, length)))
        {
            let bar = Placement::of_bar(edge, (size, length), align);
            let read = (
                bar.edge(),
                bar.bar_size(),
                bar.bar_length(),
                bar.bar_align(),
            );
            assert_eq!(read, (edge, size, length, align));
        }
    }
}
