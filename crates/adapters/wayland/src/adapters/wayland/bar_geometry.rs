//! Where a bar's layer surface sits on its output and what it reserves there, worked out from the
//! bar's config alone so every edge, length and alignment is testable without a compositor.
use super::bar_overhang::Overhang;
use super::bar_sizing::{Axis, BarSizing, edge_axis};
use super::slide_path::{Resting, SlidePath, SlideRoute};
use cranky_config::domain::{BarConfig, Edge, Exclusivity, KeyboardMode, MarginConfig};
use cranky_primitives::geometry::{Rect, Size};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1,
};

/// The first `zwlr_layer_shell_v1` version that has `set_exclusive_edge`.
const EXCLUSIVE_EDGE_VERSION: u32 = 5;

/// The first `zwlr_layer_shell_v1` version that has `on_demand` keyboard interactivity.
pub(super) const ON_DEMAND_VERSION: u32 = 4;

/// `logical` in buffer pixels at `scale`, so a buffer is always a whole multiple of the scale the
/// compositor checks it against, whatever size a configure carries.
pub(super) fn physical_size(logical: Size, scale: i32) -> Size {
    let factor = u32::try_from(scale).unwrap_or(1).max(1);
    Size::new(
        logical.width().saturating_mul(factor),
        logical.height().saturating_mul(factor),
    )
}

/// The length a bar's buffer starts at along an edge it fills, until its first configure.
const INITIAL_LENGTH: u32 = 1920;

/// How a bar tells the compositor which edge its exclusive zone belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExclusiveEdge {
    /// The anchors name one edge, or no zone is reserved, so the zone is unambiguous.
    NotNeeded,
    /// The zone belongs to this edge, named with `set_exclusive_edge`.
    Named(Anchor),
    /// The zone needs an edge named but the compositor's layer shell is older than version 5, so
    /// it counts the zone as zero.
    Unsupported,
}

/// The anchors, requested size, margins and exclusive zone of one bar's layer surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct BarGeometry {
    anchor: Anchor,
    width: u32,
    height: u32,
    margin: MarginConfig,
    zone: i32,
    exclusive_edge: ExclusiveEdge,
    keyboard: KeyboardMode,
    shell_version: u32,
    overhang: Overhang,
}

impl BarGeometry {
    /// The geometry of `bar` as above, with its thickness and length worked out from `sizing`.
    pub(in super::super) fn from_bar_sized(
        bar: &BarConfig,
        shell_version: u32,
        sizing: &BarSizing,
    ) -> Self {
        let thickness = sizing.thickness(bar);
        let (width, height) = (sizing.width(bar), sizing.height(bar));
        let margin = *bar.margin();
        let anchor = anchors(bar, (width, height));
        let zone = zone(bar, thickness, &margin);
        Self {
            anchor,
            width,
            height,
            margin,
            zone,
            exclusive_edge: exclusive_edge(bar, (anchor, zone), shell_version),
            keyboard: effective_keyboard(bar.keyboard(), shell_version),
            shell_version,
            overhang: Overhang::new(0, bar.edge()),
        }
    }

    /// This geometry with a surface `thickness` pixels thicker than the bar, which the zone
    /// does not reserve.
    pub(super) const fn with_overhang(mut self, thickness: u32) -> Self {
        self.overhang = self.overhang.with_thickness(thickness);
        self
    }

    /// The strip `thickness` thick past this geometry's bar.
    pub(super) const fn overhang_of(&self, thickness: u32) -> Overhang {
        self.overhang.with_thickness(thickness)
    }

    /// Where the bar lies on a surface configured as `configured`: all of it until the
    /// compositor has sized it as asked, overhang included.
    pub(super) fn body(&self, configured: Size) -> Rect {
        let asked = self.requested_size();
        let answered = [
            (asked.width(), configured.width()),
            (asked.height(), configured.height()),
        ]
        .iter()
        .all(|&(asked, configured)| asked == 0 || asked == configured);
        let thickness = if answered {
            self.overhang.thickness()
        } else {
            0
        };
        self.overhang.with_thickness(thickness).body(configured)
    }

    /// The layer-shell version this geometry was worked out for.
    pub(super) const fn shell_version(&self) -> u32 {
        self.shell_version
    }

    /// Whether the bar asks for `on_demand` keyboard focus on a layer shell that cannot give it.
    pub(super) fn keyboard_fell_back(bar: &BarConfig, shell_version: u32) -> bool {
        bar.keyboard() != effective_keyboard(bar.keyboard(), shell_version)
    }

    /// How the zone's edge is named, or why it cannot be.
    pub(super) const fn exclusive_edge(&self) -> ExclusiveEdge {
        self.exclusive_edge
    }

    /// The size the layer surface is asked for, 0 on an axis the compositor sizes.
    pub(super) fn requested_size(&self) -> Size {
        self.overhang.around(Size::new(self.width, self.height))
    }

    /// The size a new buffer starts at: the requested size, with the axis the compositor sizes
    /// at its initial length.
    pub(super) fn initial_size(&self) -> Size {
        let asked = self.requested_size();
        Size::new(initial(asked.width()), initial(asked.height()))
    }

    /// Anchors `layer_surface` and sizes it, with its margins and exclusive zone.
    pub(super) fn apply(&self, layer_surface: &ZwlrLayerSurfaceV1) {
        layer_surface.set_anchor(self.anchor);
        let asked = self.requested_size();
        layer_surface.set_size(asked.width(), asked.height());
        layer_surface.set_margin(
            self.margin.top().value(),
            self.margin.right().value(),
            self.margin.bottom().value(),
            self.margin.left().value(),
        );
        layer_surface.set_exclusive_zone(self.zone);
        layer_surface.set_keyboard_interactivity(match self.keyboard {
            KeyboardMode::None => KeyboardInteractivity::None,
            KeyboardMode::OnDemand => KeyboardInteractivity::OnDemand,
            KeyboardMode::Exclusive => KeyboardInteractivity::Exclusive,
        });
        if let ExclusiveEdge::Named(edge) = self.exclusive_edge {
            layer_surface.set_exclusive_edge(edge);
        }
    }
}

impl BarGeometry {
    /// The path of a slide along `route` of the surface: of its requested size, with each axis
    /// the compositor sizes as large as `configured`.
    pub(super) fn slide_path(&self, route: SlideRoute, configured: Size) -> SlidePath {
        let or_configured = |requested, configured| match requested {
            0 => configured,
            requested => requested,
        };
        let asked = self.requested_size();
        let size = Size::new(
            or_configured(asked.width(), configured.width()),
            or_configured(asked.height(), configured.height()),
        );
        Resting::new(self.anchor, self.rest_margin()).path(route, size)
    }

    /// The margins (top, right, bottom, left) the bar rests at.
    pub(super) const fn rest_margin(&self) -> [i32; 4] {
        [
            self.margin.top().value(),
            self.margin.right().value(),
            self.margin.bottom().value(),
            self.margin.left().value(),
        ]
    }

    /// Puts back the anchors and the size a slide changed.
    pub(super) fn reanchor(&self, layer_surface: &ZwlrLayerSurfaceV1) {
        layer_surface.set_anchor(self.anchor);
        let asked = self.requested_size();
        layer_surface.set_size(asked.width(), asked.height());
    }

    /// Takes the exclusive zone away, as a hide starts: a bar that reserved space reserves none,
    /// and a free one keeps ignoring the others' zones so it does not jump while it slides.
    pub(super) fn release_zone(&self, layer_surface: &ZwlrLayerSurfaceV1) {
        layer_surface.set_exclusive_zone(self.zone.min(0));
    }

    /// Gives back the exclusive zone, as a hide took it away.
    pub(super) fn restore_zone(&self, layer_surface: &ZwlrLayerSurfaceV1) {
        layer_surface.set_exclusive_zone(self.zone);
    }
}

const fn initial(requested: u32) -> u32 {
    if requested == 0 {
        INITIAL_LENGTH
    } else {
        requested
    }
}

const fn edge_anchor(edge: Edge) -> Anchor {
    match edge {
        Edge::Top => Anchor::Top,
        Edge::Bottom => Anchor::Bottom,
        Edge::Left => Anchor::Left,
        Edge::Right => Anchor::Right,
    }
}

/// The sides `bar`'s anchor names, plus both ends of an axis the compositor sizes, the one
/// whose requested size is 0.
fn anchors(bar: &BarConfig, (width, height): (u32, u32)) -> Anchor {
    let anchor = bar.placement().anchor();
    let named = [anchor.top_or_bottom(), anchor.left_or_right()]
        .into_iter()
        .flatten()
        .fold(Anchor::empty(), |sides, edge| sides | edge_anchor(edge));
    let across = if width == 0 {
        Anchor::Left | Anchor::Right
    } else {
        Anchor::empty()
    };
    let down = if height == 0 {
        Anchor::Top | Anchor::Bottom
    } else {
        Anchor::empty()
    };
    named | across | down
}

/// Whether `anchor` has a corner and no whole edge, so the zone's edge is ambiguous.
const fn is_cornered(anchor: Anchor) -> bool {
    let top_or_bottom = anchor.contains(Anchor::Top) != anchor.contains(Anchor::Bottom);
    let left_or_right = anchor.contains(Anchor::Left) != anchor.contains(Anchor::Right);
    top_or_bottom && left_or_right
}

/// What a bar that reserves nothing sends as its zone: -1, which tells the compositor to ignore
/// the zones of other bars, so the margins count from the output's edge. A zone of 0 would lay
/// the bar out inside the space the other bars leave, adding their thickness to its margin.
const FREE_ZONE: i32 = -1;

/// The thickness plus the margins on both sides across the edge, or [`FREE_ZONE`] for a bar that
/// reserves nothing.
fn zone(bar: &BarConfig, thickness: u32, margin: &MarginConfig) -> i32 {
    if bar.exclusive() == Exclusivity::Free || thickness == 0 {
        return FREE_ZONE;
    }
    let across = match edge_axis(bar.edge()) {
        Axis::Horizontal => margin.top().value().saturating_add(margin.bottom().value()),
        Axis::Vertical => margin.left().value().saturating_add(margin.right().value()),
    };
    i32::try_from(thickness)
        .unwrap_or(i32::MAX)
        .saturating_add(across)
}

/// `keyboard` as a layer shell of `shell_version` can give it.
const fn effective_keyboard(keyboard: KeyboardMode, shell_version: u32) -> KeyboardMode {
    match keyboard {
        KeyboardMode::OnDemand if shell_version < ON_DEMAND_VERSION => KeyboardMode::None,
        other => other,
    }
}

fn exclusive_edge(
    bar: &BarConfig,
    (anchor, zone): (Anchor, i32),
    shell_version: u32,
) -> ExclusiveEdge {
    if zone <= 0 || !is_cornered(anchor) {
        return ExclusiveEdge::NotNeeded;
    }
    if shell_version >= EXCLUSIVE_EDGE_VERSION {
        return ExclusiveEdge::Named(edge_anchor(bar.edge()));
    }
    ExclusiveEdge::Unsupported
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::{
        Anchor as SurfaceAnchor, AxisMargins, BarAlign, BarLength, BarName, BarSize, Extent,
        Extents, MarginConfig, MarginOffset, Placement,
    };

    const THICKNESS: u32 = 30;

    fn bar(edge: Edge, length: BarLength, align: BarAlign) -> BarConfig {
        BarConfig::named(BarName::main())
            .with_edge(edge)
            .with_length(length)
            .with_align(align)
            .with_size(BarSize::Pixels(THICKNESS))
    }

    fn geometry_of(bar: &BarConfig, version: u32) -> BarGeometry {
        BarGeometry::from_bar(bar, version)
    }

    fn fill(edge: Edge) -> BarGeometry {
        geometry_of(&bar(edge, BarLength::Fill, BarAlign::Center), 5)
    }

    /// A horizontal bar anchors its edge and both ends, 30 high and left to the compositor along.
    #[test]
    fn test_a_filling_horizontal_bar_anchors_its_edge_and_both_ends() {
        for (edge, edge_anchor) in [(Edge::Top, Anchor::Top), (Edge::Bottom, Anchor::Bottom)] {
            let geometry = fill(edge);
            assert_eq!(geometry.anchor, edge_anchor | Anchor::Left | Anchor::Right);
            assert_eq!((geometry.width, geometry.height), (0, 30));
            assert_eq!(geometry.zone, 30);
            assert_eq!(geometry.exclusive_edge, ExclusiveEdge::NotNeeded);
        }
    }

    /// A vertical bar anchors its edge and both ends, 30 wide and left to the compositor along.
    #[test]
    fn test_a_filling_vertical_bar_anchors_its_edge_and_both_ends() {
        for (edge, edge_anchor) in [(Edge::Left, Anchor::Left), (Edge::Right, Anchor::Right)] {
            let geometry = fill(edge);
            assert_eq!(geometry.anchor, edge_anchor | Anchor::Top | Anchor::Bottom);
            assert_eq!((geometry.width, geometry.height), (30, 0));
            assert_eq!(geometry.zone, 30);
            assert_eq!(geometry.exclusive_edge, ExclusiveEdge::NotNeeded);
        }
    }

    /// A pixel length is the size along the edge, and `center` anchors the edge alone.
    #[test]
    fn test_a_centred_bar_anchors_only_its_edge() {
        let horizontal = geometry_of(&bar(Edge::Top, BarLength::Pixels(400), BarAlign::Center), 5);
        assert_eq!(horizontal.anchor, Anchor::Top);
        assert_eq!((horizontal.width, horizontal.height), (400, 30));
        let vertical = geometry_of(
            &bar(Edge::Right, BarLength::Pixels(300), BarAlign::Center),
            5,
        );
        assert_eq!(vertical.anchor, Anchor::Right);
        assert_eq!((vertical.width, vertical.height), (30, 300));
        assert_eq!(vertical.exclusive_edge, ExclusiveEdge::NotNeeded);
    }

    /// `start` is the left or top end of the edge, `end` the right or bottom one, and the zone
    /// is then bound to the edge with `set_exclusive_edge`.
    #[test]
    fn test_start_and_end_anchor_a_corner_and_name_the_exclusive_edge() {
        let cases = [
            (Edge::Top, BarAlign::Start, Anchor::Top | Anchor::Left),
            (Edge::Bottom, BarAlign::End, Anchor::Bottom | Anchor::Right),
            (Edge::Left, BarAlign::Start, Anchor::Left | Anchor::Top),
            (Edge::Right, BarAlign::End, Anchor::Right | Anchor::Bottom),
        ];
        for (edge, align, anchor) in cases {
            let geometry = geometry_of(&bar(edge, BarLength::Pixels(200), align), 5);
            assert_eq!(geometry.anchor, anchor, "{edge:?} {align:?}");
            assert_eq!(geometry.zone, 30, "{edge:?} {align:?}");
            let named = ExclusiveEdge::Named(edge_anchor(edge));
            assert_eq!(geometry.exclusive_edge, named, "{edge:?} {align:?}");
        }
    }

    /// Below layer-shell 5 the anchors stay as configured and the zone is flagged as not
    /// reserved, rather than the bar moving.
    #[test]
    fn test_an_old_layer_shell_keeps_the_corner_and_flags_the_zone() {
        let aligned = bar(Edge::Top, BarLength::Pixels(200), BarAlign::End);
        let old = geometry_of(&aligned, 4);
        assert_eq!(old.anchor, Anchor::Top | Anchor::Right);
        assert_eq!(old.exclusive_edge, ExclusiveEdge::Unsupported);
        assert_eq!(old.shell_version(), 4);
        let free = geometry_of(&aligned.with_exclusive(Exclusivity::Free), 4);
        assert_eq!(free.exclusive_edge, ExclusiveEdge::NotNeeded);
    }

    /// A bar that is not exclusive reserves nothing, ignores the zones of other bars (-1, not
    /// 0, which would stack its margin on their thickness) and needs no edge named.
    #[test]
    fn test_a_free_bar_reserves_no_zone() {
        let free = bar(Edge::Left, BarLength::Pixels(200), BarAlign::Start)
            .with_exclusive(Exclusivity::Free);
        let geometry = geometry_of(&free, 5);
        assert_eq!(geometry.zone, -1);
        assert_eq!(geometry.exclusive_edge, ExclusiveEdge::NotNeeded);
    }

    /// The drawer example: a free right-edge `auto` bar with a positive top margin fills the
    /// edge, takes its margins from the output's edge and reserves nothing, so no negative
    /// margin is needed.
    #[test]
    fn test_a_free_auto_bar_with_a_top_margin_fills_the_edge_without_a_negative_margin() {
        let margin = MarginConfig::new(
            AxisMargins::new(MarginOffset::new(48), MarginOffset::new(8)),
            AxisMargins::new(MarginOffset::new(8), MarginOffset::new(0)),
        );
        let drawer = bar(Edge::Right, BarLength::Fill, BarAlign::Center)
            .with_size(BarSize::Auto)
            .with_margin(margin)
            .with_exclusive(Exclusivity::Free);
        let geometry = geometry_of(&drawer, 5);
        assert_eq!(geometry.height, 0, "the compositor fills the edge");
        assert_eq!(geometry.rest_margin(), [48, 0, 8, 8]);
        assert_eq!(geometry.zone, -1);
    }

    /// The zone adds the margins across the edge: top and bottom for a horizontal bar, left and
    /// right for a vertical one.
    #[test]
    fn test_the_zone_counts_the_margins_across_the_edge() {
        let margin = MarginConfig::new(
            AxisMargins::new(MarginOffset::new(1), MarginOffset::new(2)),
            AxisMargins::new(MarginOffset::new(10), MarginOffset::new(20)),
        );
        let zone_of = |edge| {
            let bar = bar(edge, BarLength::Fill, BarAlign::Center).with_margin(margin);
            BarGeometry::from_bar(&bar, 5).zone
        };
        assert_eq!(zone_of(Edge::Top), 33);
        assert_eq!(zone_of(Edge::Bottom), 33);
        assert_eq!(zone_of(Edge::Left), 60);
        assert_eq!(zone_of(Edge::Right), 60);
    }

    /// A percentage with no output size known yet fills like `"fill"`.
    #[test]
    fn test_a_percentage_length_fills_until_the_output_is_known() {
        let percent = geometry_of(&bar(Edge::Top, BarLength::Percent(50.0), BarAlign::End), 5);
        assert_eq!(percent.anchor, fill(Edge::Top).anchor);
        assert_eq!(percent.width, 0);
        assert_eq!(percent.exclusive_edge, ExclusiveEdge::NotNeeded);
    }

    fn sized(config: &BarConfig, measured: Option<u32>) -> BarGeometry {
        let sizing = BarSizing::new(measured, Some(Size::new(1000, 800)));
        BarGeometry::from_bar_sized(config, 5, &sizing)
    }

    /// A percentage on a known output asks for that many pixels, aligned like a pixel length, and
    /// names the zone's edge because the anchors have a corner.
    #[test]
    fn test_a_percentage_length_is_a_pixel_extent_on_a_known_output() {
        let percent = bar(Edge::Top, BarLength::Percent(50.0), BarAlign::End);
        let geometry = sized(&percent, None);
        assert_eq!((geometry.width, geometry.height), (500, THICKNESS));
        assert_eq!(geometry.anchor, Anchor::Top | Anchor::Right);
        assert_eq!(geometry.exclusive_edge, ExclusiveEdge::Named(Anchor::Top));
        let vertical = sized(
            &bar(Edge::Left, BarLength::Percent(50.0), BarAlign::Start),
            None,
        );
        assert_eq!((vertical.width, vertical.height), (THICKNESS, 400));
    }

    /// An `auto` bar is as thick as its content measured, and its zone, requested size and the
    /// travel of a slide off its edge follow.
    #[test]
    fn test_an_auto_bar_follows_its_measured_thickness() {
        let auto = bar(Edge::Top, BarLength::Fill, BarAlign::Center).with_size(BarSize::Auto);
        let geometry = sized(&auto, Some(48));
        assert_eq!((geometry.width, geometry.height), (0, 48));
        assert_eq!(geometry.zone, 48);
        assert_eq!(geometry.requested_size(), Size::new(0, 48));
        assert_eq!(
            geometry
                .slide_path(SlideRoute::new(Edge::Top, None), geometry.initial_size())
                .margin(1.0),
            [-48, 0, 0, 0]
        );
        let taller = sized(&auto, Some(60));
        assert_eq!(taller.zone, 60);
        assert_eq!(
            taller
                .slide_path(SlideRoute::new(Edge::Top, None), taller.initial_size())
                .margin(1.0),
            [-60, 0, 0, 0]
        );
        let vertical = sized(&auto.with_edge(Edge::Left), Some(70));
        assert_eq!((vertical.width, vertical.height), (70, 0));
    }

    /// Each anchor asks layer shell for the sides it names, and `center` for none.
    #[test]
    fn each_anchor_gives_its_layer_shell_anchors() {
        let expected = [
            (SurfaceAnchor::TopLeft, Anchor::Top | Anchor::Left),
            (SurfaceAnchor::Top, Anchor::Top),
            (SurfaceAnchor::TopRight, Anchor::Top | Anchor::Right),
            (SurfaceAnchor::Left, Anchor::Left),
            (SurfaceAnchor::Center, Anchor::empty()),
            (SurfaceAnchor::Right, Anchor::Right),
            (SurfaceAnchor::BottomLeft, Anchor::Bottom | Anchor::Left),
            (SurfaceAnchor::Bottom, Anchor::Bottom),
            (SurfaceAnchor::BottomRight, Anchor::Bottom | Anchor::Right),
        ];
        for (anchor, sides) in expected {
            let geometry = surface(anchor, Extent::Pixels(60), Extent::Pixels(20));
            assert_eq!(geometry.anchor, sides, "{anchor:?}");
            assert_eq!(geometry.requested_size(), Size::new(60, 20), "{anchor:?}");
        }
    }

    /// `fill` anchors both ends of its axis and asks for 0 there, on either axis or both.
    #[test]
    fn a_filled_axis_anchors_both_of_its_ends() {
        let wide = surface(SurfaceAnchor::Center, Extent::Fill, Extent::Pixels(20));
        assert_eq!(wide.anchor, Anchor::Left | Anchor::Right);
        assert_eq!(wide.requested_size(), Size::new(0, 20));

        let tall = surface(SurfaceAnchor::TopRight, Extent::Pixels(20), Extent::Fill);
        assert_eq!(tall.anchor, Anchor::Top | Anchor::Bottom | Anchor::Right);
        assert_eq!(tall.requested_size(), Size::new(20, 0));

        let all = surface(SurfaceAnchor::Center, Extent::Fill, Extent::Fill);
        assert_eq!(all.anchor, Anchor::all());
        assert_eq!(all.requested_size(), Size::new(0, 0));
    }

    /// A share and `auto` are pixels on either axis: the share of the output, and what the
    /// content measured.
    #[test]
    fn a_share_and_auto_size_either_axis() {
        let sizing = BarSizing::new(Some(70), Some(Size::new(1000, 800)));
        let geometry = |width, height| {
            let placement = Placement::new(SurfaceAnchor::Center, Extents::new(width, height));
            let config = BarConfig::default()
                .with_placement(placement)
                .with_exclusive(Exclusivity::Free);
            BarGeometry::from_bar_sized(&config, 5, &sizing).requested_size()
        };

        assert_eq!(
            geometry(Extent::Percent(50.0), Extent::Auto),
            Size::new(500, 70)
        );
        assert_eq!(
            geometry(Extent::Auto, Extent::Percent(25.0)),
            Size::new(70, 200)
        );
    }

    fn surface(anchor: SurfaceAnchor, width: Extent, height: Extent) -> BarGeometry {
        let placement = Placement::new(anchor, Extents::new(width, height));
        let config = BarConfig::default()
            .with_placement(placement)
            .with_exclusive(Exclusivity::Free);
        BarGeometry::from_bar(&config, 5)
    }

    /// A buffer is the logical size times the scale, and a scale below 1 leaves it alone.
    #[test]
    fn test_a_physical_size_is_a_whole_multiple_of_the_scale() {
        assert_eq!(physical_size(Size::new(40, 675), 2), Size::new(80, 1350));
        assert_eq!(physical_size(Size::new(40, 675), 1), Size::new(40, 675));
        assert_eq!(physical_size(Size::new(40, 675), 0), Size::new(40, 675));
    }

    /// The axis the compositor sizes starts at the initial length; the other keeps its size.
    #[test]
    fn test_the_initial_size_fills_only_the_unsized_axis() {
        assert_eq!(fill(Edge::Top).initial_size(), Size::new(1920, 30));
        assert_eq!(fill(Edge::Left).initial_size(), Size::new(30, 1920));
        let sized = geometry_of(&bar(Edge::Top, BarLength::Pixels(400), BarAlign::Center), 5);
        assert_eq!(sized.initial_size(), Size::new(400, 30));
    }

    /// `zwlr_layer_surface_v1.set_keyboard_interactivity`.
    const SET_KEYBOARD_INTERACTIVITY: u16 = 4;

    /// What `apply` asks the compositor for as keyboard interactivity (0 none, 1 exclusive, 2 on
    /// demand) for a bar with `keyboard` on a layer shell of `version`.
    fn interactivity(keyboard: KeyboardMode, version: u32) -> u32 {
        use crate::adapters::wayland::tests::fixture::Fake;
        use crate::adapters::wayland::tests::fixture::wire::id;
        let fake = Fake::new();
        let bar_fixture = fake.bar("DP-1", 1);
        let layer_surface = bar_fixture.layer_surface.clone();
        let config = bar(Edge::Top, BarLength::Fill, BarAlign::Center).with_keyboard(keyboard);
        fake.requests();
        geometry_of(&config, version).apply(&layer_surface);
        let requests = fake.requests();
        let request = requests
            .iter()
            .find(|request| {
                request.object == id(&layer_surface) && request.opcode == SET_KEYBOARD_INTERACTIVITY
            })
            .expect("a keyboard interactivity request");
        request.arg
    }

    #[test]
    fn test_each_keyboard_mode_reaches_the_layer_surface() {
        assert_eq!(interactivity(KeyboardMode::None, 5), 0);
        assert_eq!(interactivity(KeyboardMode::Exclusive, 5), 1);
        assert_eq!(interactivity(KeyboardMode::OnDemand, 5), 2);
        assert_eq!(interactivity(KeyboardMode::OnDemand, 4), 2);
    }

    #[test]
    fn test_on_demand_is_never_requested_below_layer_shell_version_4() {
        assert_eq!(interactivity(KeyboardMode::OnDemand, 3), 0);
        assert_eq!(interactivity(KeyboardMode::Exclusive, 3), 1);
        assert_eq!(interactivity(KeyboardMode::None, 3), 0);
    }

    #[test]
    fn test_only_on_demand_below_version_4_is_a_fallback() {
        let on_demand =
            bar(Edge::Top, BarLength::Fill, BarAlign::Center).with_keyboard(KeyboardMode::OnDemand);
        assert!(BarGeometry::keyboard_fell_back(&on_demand, 3));
        assert!(!BarGeometry::keyboard_fell_back(&on_demand, 4));
        let exclusive = on_demand.with_keyboard(KeyboardMode::Exclusive);
        assert!(!BarGeometry::keyboard_fell_back(&exclusive, 3));
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl BarGeometry {
        /// The geometry of `bar`, as resolved for its output, on a layer shell of `shell_version`,
        /// with nothing known yet about its content or its output.
        pub(in super::super) fn from_bar(bar: &BarConfig, shell_version: u32) -> Self {
            Self::from_bar_sized(bar, shell_version, &BarSizing::unknown())
        }
    }
}
