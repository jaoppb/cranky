//! The way a sliding surface travels. Layer-shell margins only move a surface along the sides it
//! is anchored to, so a slide through such a side moves that margin, and a slide toward any
//! other side first anchors the surface to the top left corner where it stands, then moves it
//! until it is off the output. Worked out from the geometry and two sizes alone.
use super::bar_sizing::rounded;
use cranky_primitives::Edge;
use cranky_primitives::geometry::Size;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    Anchor, ZwlrLayerSurfaceV1,
};

/// Which edge a slide goes through, and the logical size of the output it goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct SlideRoute {
    edge: Edge,
    output: Option<Size>,
}

impl SlideRoute {
    /// The route through `edge` on an output `output` large.
    pub(super) const fn new(edge: Edge, output: Option<Size>) -> Self {
        Self { edge, output }
    }
}

/// The margin a slide moves and how far, and, for a re-anchored surface, where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct SlidePath {
    reanchored: Option<Size>,
    rest: [i32; 4],
    side: usize,
    travel: i32,
}

/// The place of a margin in (top, right, bottom, left), and the anchor of that side.
const fn side_of(edge: Edge) -> (usize, Anchor) {
    match edge {
        Edge::Top => (0, Anchor::Top),
        Edge::Right => (1, Anchor::Right),
        Edge::Bottom => (2, Anchor::Bottom),
        Edge::Left => (3, Anchor::Left),
    }
}

/// The anchor across the output from `edge`.
const fn opposite(edge: Edge) -> Anchor {
    match edge {
        Edge::Top => Anchor::Bottom,
        Edge::Right => Anchor::Left,
        Edge::Bottom => Anchor::Top,
        Edge::Left => Anchor::Right,
    }
}

/// The signed pixels in `value`.
fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// Where a surface `length` long starts on an axis `extent` long, given whether it is anchored
/// to the start and end of the axis and the margins there.
fn origin(
    (length, extent): (u32, u32),
    (start, end): (bool, bool),
    (before, after): (i32, i32),
) -> i32 {
    let free = signed(extent).saturating_sub(signed(length));
    match (start, end) {
        (true, _) => before,
        (false, true) => free.saturating_sub(after),
        (false, false) => free.checked_div(2).unwrap_or(0),
    }
}

/// The anchors and margins a surface rests with.
#[derive(Debug, Clone, Copy)]
pub(super) struct Resting {
    anchor: Anchor,
    margin: [i32; 4],
}

impl Resting {
    /// A surface anchored at `anchor` with `margin` (top, right, bottom, left).
    pub(super) const fn new(anchor: Anchor, margin: [i32; 4]) -> Self {
        Self { anchor, margin }
    }

    /// Whether `edge` is anchored and the side across from it is not, so its margin moves the
    /// surface.
    const fn moves_by_margin(self, edge: Edge) -> bool {
        self.anchor.contains(side_of(edge).1) && !self.anchor.contains(opposite(edge))
    }

    /// The path along `route` of a surface `size` large: by its margin, its thickness and that
    /// margin away, when that moves it; else from where it stands on an output `output` large
    /// until it is off it. Nowhere while the output's size is unknown.
    pub(super) fn path(self, route: SlideRoute, size: Size) -> SlidePath {
        let SlideRoute { edge, output } = route;
        let (place, _) = side_of(edge);
        if self.moves_by_margin(edge) {
            let thickness = match edge {
                Edge::Top | Edge::Bottom => size.height(),
                Edge::Left | Edge::Right => size.width(),
            };
            let margin = self.margin.get(place).copied().unwrap_or(0);
            return SlidePath {
                reanchored: None,
                rest: self.margin,
                side: place,
                travel: signed(thickness).saturating_add(margin).saturating_neg(),
            };
        }
        output.map_or_else(
            || SlidePath {
                rest: self.margin,
                ..SlidePath::default()
            },
            |output| self.path_off(edge, (size, output)),
        )
    }

    /// The path of a surface re-anchored at the top left of where it stands, through `edge`.
    fn path_off(self, edge: Edge, (size, output): (Size, Size)) -> SlidePath {
        let [top, right, bottom, left] = self.margin;
        let has = |side| self.anchor.contains(side);
        let x = origin(
            (size.width(), output.width()),
            (has(Anchor::Left), has(Anchor::Right)),
            (left, right),
        );
        let y = origin(
            (size.height(), output.height()),
            (has(Anchor::Top), has(Anchor::Bottom)),
            (top, bottom),
        );
        let (place, travel) = match edge {
            Edge::Top => (0, y.saturating_add(signed(size.height())).saturating_neg()),
            Edge::Left => (3, x.saturating_add(signed(size.width())).saturating_neg()),
            Edge::Bottom => (0, signed(output.height()).saturating_sub(y)),
            Edge::Right => (3, signed(output.width()).saturating_sub(x)),
        };
        SlidePath {
            reanchored: Some(size),
            rest: [y, 0, 0, x],
            side: place,
            travel,
        }
    }
}

impl SlidePath {
    /// The margins (top, right, bottom, left) of a surface `hidden` of the way gone: 0 at rest,
    /// 1 at the end of the path.
    pub(super) fn margin(&self, hidden: f64) -> [i32; 4] {
        let mut margin = self.rest;
        if let Some(value) = margin.get_mut(self.side) {
            *value = value.saturating_add(rounded(hidden * f64::from(self.travel)));
        }
        margin
    }

    /// Whether the slide anchors the surface anew, so its own anchors are put back after.
    pub(super) const fn reanchors(&self) -> bool {
        self.reanchored.is_some()
    }

    /// Puts `layer_surface` `hidden` of the way along the path. A re-anchored surface ignores
    /// the zones of others, so its margins count from the output's edges.
    pub(super) fn place(&self, layer_surface: &ZwlrLayerSurfaceV1, hidden: f64) {
        if let Some(size) = self.reanchored {
            layer_surface.set_anchor(Anchor::Top | Anchor::Left);
            layer_surface.set_size(size.width(), size.height());
            layer_surface.set_exclusive_zone(-1);
        }
        let [top, right, bottom, left] = self.margin(hidden);
        layer_surface.set_margin(top, right, bottom, left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTPUT: Size = Size::new(1000, 800);

    fn rest(anchor: Anchor) -> Resting {
        Resting::new(anchor, [8, 8, 8, 8])
    }

    /// A side the surface alone is anchored to moves it by that margin, thickness and margin far.
    #[test]
    fn an_anchored_side_moves_by_its_margin() {
        let top = rest(Anchor::Top | Anchor::Left | Anchor::Right);
        let path = top.path(SlideRoute::new(Edge::Top, Some(OUTPUT)), Size::new(984, 40));

        assert!(!path.reanchors());
        assert_eq!(path.margin(0.0), [8, 8, 8, 8]);
        assert_eq!(path.margin(1.0), [-40, 8, 8, 8]);
    }

    /// A corner slides through either of its own sides without re-anchoring.
    #[test]
    fn a_corner_moves_through_both_its_sides() {
        let corner = rest(Anchor::Top | Anchor::Right);
        let size = Size::new(360, 100);

        assert_eq!(
            corner
                .path(SlideRoute::new(Edge::Right, None), size)
                .margin(1.0),
            [8, -360, 8, 8]
        );
        assert_eq!(
            corner
                .path(SlideRoute::new(Edge::Top, None), size)
                .margin(1.0),
            [-100, 8, 8, 8]
        );
    }

    /// A centred surface starts where the compositor put it and ends past the side it names.
    #[test]
    fn a_centred_surface_goes_off_the_output() {
        let centre = rest(Anchor::empty());
        let size = Size::new(600, 300);
        let ends = [
            (Edge::Top, [-300, 0, 0, 200]),
            (Edge::Bottom, [800, 0, 0, 200]),
            (Edge::Left, [250, 0, 0, -600]),
            (Edge::Right, [250, 0, 0, 1000]),
        ];
        for (edge, end) in ends {
            let path = centre.path(SlideRoute::new(edge, Some(OUTPUT)), size);
            assert!(path.reanchors());
            assert_eq!(path.margin(0.0), [250, 0, 0, 200], "{edge:?}");
            assert_eq!(path.margin(1.0), end, "{edge:?}");
        }
    }

    /// A side the surface does not touch, and one it is anchored to both ends of, re-anchor.
    #[test]
    fn an_untouched_or_filled_axis_is_left_from_where_the_surface_stands() {
        let bottom_right = rest(Anchor::Bottom | Anchor::Right);
        let size = Size::new(100, 50);
        let path = bottom_right.path(SlideRoute::new(Edge::Left, Some(OUTPUT)), size);
        assert_eq!(path.margin(0.0), [742, 0, 0, 892]);
        assert_eq!(path.margin(1.0), [742, 0, 0, -100]);

        let top = rest(Anchor::Top | Anchor::Left | Anchor::Right);
        let sideways = top.path(
            SlideRoute::new(Edge::Right, Some(OUTPUT)),
            Size::new(984, 40),
        );
        assert_eq!(sideways.margin(1.0), [8, 0, 0, 1000]);
    }

    #[test]
    fn a_surface_with_no_known_output_stays_put() {
        let path = rest(Anchor::empty()).path(SlideRoute::new(Edge::Top, None), Size::new(9, 9));

        assert_eq!(path.margin(1.0), [8, 8, 8, 8]);
    }
}
