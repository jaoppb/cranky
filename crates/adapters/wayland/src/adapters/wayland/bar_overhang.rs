//! What a bar's root draws past the bar: a strip of its surface on the side facing away from the
//! bar's edge. The surface takes it and nothing else does: it reserves no space, takes no
//! pointer, and the root, its popups and its tooltips are placed by the bar without it.
use super::types::WaylandBar;
use cranky_primitives::Edge;
use cranky_primitives::geometry::{Position, Rect, Size};

/// The strip `thickness` logical pixels thick past a bar on `edge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Overhang {
    thickness: u32,
    edge: Edge,
}

impl Overhang {
    pub(super) const fn new(thickness: u32, edge: Edge) -> Self {
        Self { thickness, edge }
    }

    pub(super) const fn thickness(self) -> u32 {
        self.thickness
    }

    /// The same strip, `thickness` thick.
    pub(super) const fn with_thickness(self, thickness: u32) -> Self {
        Self::new(thickness, self.edge)
    }

    /// The surface of a bar of `size`: the strip added across the edge, unless the compositor
    /// sizes that axis.
    pub(super) fn around(self, size: Size) -> Size {
        let grown = |length: u32| match length {
            0 => 0,
            length => length.saturating_add(self.thickness),
        };
        match self.edge {
            Edge::Top | Edge::Bottom => Size::new(size.width(), grown(size.height())),
            Edge::Left | Edge::Right => Size::new(grown(size.width()), size.height()),
        }
    }

    /// Where the bar lies on a surface of `surface`: all of it but the strip, which comes before
    /// the bar on a bottom or right edge.
    pub(super) fn body(self, surface: Size) -> Rect {
        let (width, height) = (surface.width(), surface.height());
        let less = |length: u32| length.saturating_sub(self.thickness);
        let past =
            |length: u32| i32::try_from(length.saturating_sub(less(length))).unwrap_or(i32::MAX);
        let (origin, size) = match self.edge {
            Edge::Top => (Position::new(0, 0), Size::new(width, less(height))),
            Edge::Bottom => (
                Position::new(0, past(height)),
                Size::new(width, less(height)),
            ),
            Edge::Left => (Position::new(0, 0), Size::new(less(width), height)),
            Edge::Right => (
                Position::new(past(width), 0),
                Size::new(less(width), height),
            ),
        };
        Rect::new(origin, size)
    }
}

impl WaylandBar {
    /// Where the bar lies on its surface as it is configured now.
    pub(super) fn body(&self) -> Rect {
        self.geometry.body(Size::new(self.width, self.height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(rect: Rect) -> (i32, i32, u32, u32) {
        (rect.x(), rect.y(), rect.width(), rect.height())
    }

    #[test]
    fn the_surface_grows_across_the_edge_and_the_bar_keeps_its_place_on_it() {
        let cases = [
            (Edge::Top, (100, 32), (0, 0, 100, 30)),
            (Edge::Bottom, (100, 32), (0, 2, 100, 30)),
            (Edge::Left, (102, 30), (0, 0, 100, 30)),
            (Edge::Right, (102, 30), (2, 0, 100, 30)),
        ];
        for (edge, (width, height), body) in cases {
            let overhang = Overhang::new(2, edge);
            let surface = overhang.around(Size::new(100, 30));
            assert_eq!(
                (surface.width(), surface.height()),
                (width, height),
                "{edge:?}"
            );
            assert_eq!(area(overhang.body(surface)), body, "{edge:?}");
        }
    }

    #[test]
    fn an_axis_the_compositor_sizes_is_left_to_it() {
        let surface = Overhang::new(2, Edge::Top).around(Size::new(0, 0));
        assert_eq!((surface.width(), surface.height()), (0, 0));
    }
}
