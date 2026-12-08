//! Which way a popup or tooltip opens from its bar, worked out from the bar's edge alone so every
//! edge is testable without a compositor: the positioner's anchor, gravity and constraint
//! adjustment, how `[popup].offset` maps onto the screen, and the anchor rectangle.
use super::floating_anchor::ModuleAnchorBounds;
use cranky_config::domain::Edge;
use cranky_primitives::PopupOffset;
use wayland_protocols::xdg::shell::client::xdg_positioner::{
    Anchor as XdgAnchor, ConstraintAdjustment, Gravity as XdgGravity,
};

/// The side of its bar a popup or tooltip opens on: away from the bar's `edge`, which keeps a
/// popup beside the bar and, through the constraint adjustment, inside the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PopupPlacement {
    edge: Edge,
}

impl PopupPlacement {
    /// The placement of popups of a bar on `edge`.
    pub(super) const fn new(edge: Edge) -> Self {
        Self { edge }
    }

    /// The placement panels and nested popups keep: below the anchor, as for a top bar.
    pub(super) const fn top() -> Self {
        Self::new(Edge::Top)
    }

    /// The point of the anchor rectangle the popup hangs from.
    pub(super) const fn anchor(self) -> XdgAnchor {
        match self.edge {
            Edge::Top => XdgAnchor::Bottom,
            Edge::Bottom => XdgAnchor::Top,
            Edge::Left => XdgAnchor::Right,
            Edge::Right => XdgAnchor::Left,
        }
    }

    /// The side of the anchor the popup grows towards.
    pub(super) const fn gravity(self) -> XdgGravity {
        match self.edge {
            Edge::Top => XdgGravity::Bottom,
            Edge::Bottom => XdgGravity::Top,
            Edge::Left => XdgGravity::Right,
            Edge::Right => XdgGravity::Left,
        }
    }

    /// How the compositor moves a popup that would leave the output: it slides on both axes and
    /// flips only across the bar, so a popup near the end of a bar slides along the edge.
    pub(super) fn adjustment(self) -> ConstraintAdjustment {
        let flip = match self.edge {
            Edge::Top | Edge::Bottom => ConstraintAdjustment::FlipY,
            Edge::Left | Edge::Right => ConstraintAdjustment::FlipX,
        };
        ConstraintAdjustment::SlideX | ConstraintAdjustment::SlideY | flip
    }

    /// `offset` on screen: `dy` is the gap from the bar's edge, whichever edge it is, and `dx` the
    /// shift along the bar, in screen coordinates.
    pub(super) const fn offset(self, offset: PopupOffset) -> PopupOffset {
        let (shift, gap) = (offset.dx(), offset.dy());
        match self.edge {
            Edge::Top => PopupOffset::new(shift, gap),
            Edge::Bottom => PopupOffset::new(shift, gap.saturating_neg()),
            Edge::Left => PopupOffset::new(gap, shift),
            Edge::Right => PopupOffset::new(gap.saturating_neg(), shift),
        }
    }

    /// `bounds`, a module's place in the bar, stretched across the bar's whole thickness (`bar` is its width and height): a popup
    /// anchors on the bar's column however far from the edge the module sits.
    pub(super) const fn column(
        self,
        bounds: ModuleAnchorBounds,
        bar: (i32, i32),
    ) -> ModuleAnchorBounds {
        let (bar_width, bar_height) = bar;
        match self.edge {
            Edge::Top | Edge::Bottom => ModuleAnchorBounds {
                y: 0,
                height: bar_height,
                ..bounds
            },
            Edge::Left | Edge::Right => ModuleAnchorBounds {
                x: 0,
                width: bar_width,
                ..bounds
            },
        }
    }

    /// The 1x1 rectangle a tooltip anchors on: at `along` on the bar's inner edge, one pixel
    /// outside the bar's surface, `bar` wide by high.
    pub(super) const fn tooltip_rect(self, along: i32, bar: (i32, i32)) -> ModuleAnchorBounds {
        let (bar_width, bar_height) = bar;
        let (x, y) = match self.edge {
            Edge::Top => (along, bar_height),
            Edge::Bottom => (along, -1),
            Edge::Left => (bar_width, along),
            Edge::Right => (-1, along),
        };
        ModuleAnchorBounds {
            x,
            y,
            width: 1,
            height: 1,
        }
    }

    /// Whether the pointer's position along the bar is its y, not its x.
    pub(super) const fn follows_pointer_y(self) -> bool {
        matches!(self.edge, Edge::Left | Edge::Right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDGES: [Edge; 4] = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right];

    fn bounds([x, y, width, height]: [i32; 4]) -> ModuleAnchorBounds {
        ModuleAnchorBounds {
            x,
            y,
            width,
            height,
        }
    }

    fn rect(bounds: &ModuleAnchorBounds) -> [i32; 4] {
        [bounds.x, bounds.y, bounds.width, bounds.height]
    }

    #[test]
    fn a_popup_hangs_from_the_side_facing_away_and_grows_that_way() {
        let expected = [
            (Edge::Top, XdgAnchor::Bottom, XdgGravity::Bottom),
            (Edge::Bottom, XdgAnchor::Top, XdgGravity::Top),
            (Edge::Left, XdgAnchor::Right, XdgGravity::Right),
            (Edge::Right, XdgAnchor::Left, XdgGravity::Left),
        ];
        for (edge, anchor, gravity) in expected {
            let placement = PopupPlacement::new(edge);
            assert_eq!((placement.anchor(), placement.gravity()), (anchor, gravity));
        }
    }

    #[test]
    fn the_top_placement_is_what_panels_always_had() {
        let top = PopupPlacement::top();
        assert_eq!(
            (top.anchor(), top.gravity()),
            (XdgAnchor::Bottom, XdgGravity::Bottom)
        );
        assert_eq!(
            top.adjustment(),
            ConstraintAdjustment::SlideX
                | ConstraintAdjustment::SlideY
                | ConstraintAdjustment::FlipY
        );
        assert_eq!(top.offset(PopupOffset::new(3, 8)), PopupOffset::new(3, 8));
    }

    #[test]
    fn a_popup_slides_along_the_bar_and_flips_only_across_it() {
        let slides = ConstraintAdjustment::SlideX | ConstraintAdjustment::SlideY;
        for (edge, across) in [
            (Edge::Top, ConstraintAdjustment::FlipY),
            (Edge::Bottom, ConstraintAdjustment::FlipY),
            (Edge::Left, ConstraintAdjustment::FlipX),
            (Edge::Right, ConstraintAdjustment::FlipX),
        ] {
            let adjustment = PopupPlacement::new(edge).adjustment();
            assert_eq!(adjustment, slides | across, "{edge:?}");
        }
    }

    #[test]
    fn the_offset_gap_is_measured_from_the_edge_and_the_shift_runs_along_the_bar() {
        let offset = PopupOffset::new(3, 8);
        let expected = [
            (Edge::Top, PopupOffset::new(3, 8)),
            (Edge::Bottom, PopupOffset::new(3, -8)),
            (Edge::Left, PopupOffset::new(8, 3)),
            (Edge::Right, PopupOffset::new(-8, 3)),
        ];
        for (edge, screen) in expected {
            assert_eq!(PopupPlacement::new(edge).offset(offset), screen, "{edge:?}");
        }
    }

    #[test]
    fn the_column_spans_the_bar_thickness_on_its_own_axis_and_keeps_the_module_along_it() {
        let module = bounds([40, 7, 30, 12]);
        let horizontal = PopupPlacement::new(Edge::Bottom).column(module, (1920, 30));
        assert_eq!(rect(&horizontal), [40, 0, 30, 30]);

        let module = bounds([5, 200, 12, 30]);
        let vertical = PopupPlacement::new(Edge::Right).column(module, (40, 1080));
        assert_eq!(rect(&vertical), [0, 200, 40, 30]);
    }

    #[test]
    fn a_tooltip_anchors_one_pixel_outside_the_bar_at_the_pointer() {
        let expected = [
            (Edge::Top, [90, 30, 1, 1]),
            (Edge::Bottom, [90, -1, 1, 1]),
            (Edge::Left, [40, 90, 1, 1]),
            (Edge::Right, [-1, 90, 1, 1]),
        ];
        for (edge, anchor) in expected {
            let tooltip = PopupPlacement::new(edge).tooltip_rect(90, (40, 30));
            assert_eq!(rect(&tooltip), anchor, "{edge:?}");
        }
    }

    #[test]
    fn only_a_vertical_bar_follows_the_pointers_y() {
        for edge in EDGES {
            let vertical = matches!(edge, Edge::Left | Edge::Right);
            assert_eq!(PopupPlacement::new(edge).follows_pointer_y(), vertical);
        }
    }
}
