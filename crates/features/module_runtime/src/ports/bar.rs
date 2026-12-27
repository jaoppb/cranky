//! What a module may know about the bar it sits in, and what one render call is made for.
use cranky_config::domain::{Anchor, BarConfig, BarSize, Config};
use cranky_primitives::geometry::Size;
use cranky_primitives::{
    BarName, BarVariant, ContentVariant, Edge, MonitorFocus, MonitorId, Orientation,
};

/// The size a surface has on one output, as the compositor last configured it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OnScreenSize {
    /// The surface was not configured yet, or the call is for no output.
    #[default]
    Unknown,
    /// The surface's width and height in logical pixels.
    Pixels(Size),
}

impl OnScreenSize {
    /// The width in logical pixels, when it is known.
    #[must_use]
    pub const fn width(self) -> Option<u32> {
        match self {
            Self::Unknown => None,
            Self::Pixels(size) => Some(size.width()),
        }
    }

    /// The height in logical pixels, when it is known.
    #[must_use]
    pub const fn height(self) -> Option<u32> {
        match self {
            Self::Unknown => None,
            Self::Pixels(size) => Some(size.height()),
        }
    }
}

/// The bar a module sits in as its script sees it.
///
/// Its name, its anchor, the edge it sits on (none at the centre), the way it runs, its
/// thickness in pixels, `0` while the thickness is not a measured number of pixels, and the size
/// it has on the output being rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarView {
    home: BarVariant,
    edge: Option<Edge>,
    orientation: Orientation,
    size: u32,
    anchor: Anchor,
    on_screen: OnScreenSize,
}

impl Default for BarView {
    /// The `main` bar on the top edge, `0` pixels thick: what a module sees before its bar is known.
    fn default() -> Self {
        Self::new(BarName::main(), Edge::default(), 0)
    }
}

impl BarView {
    /// The view of the bar `name` on `edge`, `size` pixels thick.
    #[must_use]
    pub const fn new(name: BarName, edge: Edge, size: u32) -> Self {
        Self {
            home: BarVariant::of_bar(name),
            edge: Some(edge),
            orientation: edge.orientation(),
            size,
            anchor: match edge {
                Edge::Top => Anchor::Top,
                Edge::Bottom => Anchor::Bottom,
                Edge::Left => Anchor::Left,
                Edge::Right => Anchor::Right,
            },
            on_screen: OnScreenSize::Unknown,
        }
    }

    /// This view of a bar at the centre, which touches no edge and runs `orientation`.
    #[must_use]
    pub const fn centred(mut self, orientation: Orientation) -> Self {
        self.edge = None;
        self.anchor = Anchor::Center;
        self.orientation = orientation;
        self
    }

    /// This view of a surface that has `size` on the output being rendered.
    #[must_use]
    pub const fn with_on_screen(mut self, size: OnScreenSize) -> Self {
        self.on_screen = size;
        self
    }

    /// This view of the content variant `variant` of its bar.
    #[must_use]
    pub fn in_variant(mut self, variant: ContentVariant) -> Self {
        self.home = BarVariant::new(self.home.bar().clone(), variant);
        self
    }

    /// The view of `bar`: its edge, and its pixel size, `0` for `size = "auto"` until the bar is
    /// measured.
    #[must_use]
    pub fn from_config(bar: &BarConfig) -> Self {
        let size = match bar.size() {
            BarSize::Pixels(pixels) => pixels,
            BarSize::Auto => 0,
        };
        let view = Self::new(bar.name().clone(), bar.edge(), size);
        let placement = bar.placement();
        let anchor = placement.anchor();
        match placement.touching_edge() {
            Some(_) => Self { anchor, ..view },
            None => view.centred(placement.orientation()),
        }
    }

    /// The view of the bar `name` in `config`; a bar the configuration does not hold, which only a
    /// stale lazy spawn can name, gets the default edge and a thickness of `0`.
    #[must_use]
    pub fn in_config(config: &Config, name: &BarName) -> Self {
        config.bars().get(name).map_or_else(
            || Self::new(name.clone(), Edge::default(), 0),
            Self::from_config,
        )
    }

    /// The view of `bar` as the output `monitor` shows it while it has `focus`: the bar with every
    /// rule that matches the monitor and its focus merged over it.
    #[must_use]
    pub fn on_monitor(bar: &BarConfig, monitor: &MonitorId, focus: MonitorFocus) -> Self {
        Self::from_config(bar.resolve(monitor.as_str(), focus).bar())
    }

    /// The bar's name.
    #[must_use]
    pub const fn name(&self) -> &BarName {
        self.home.bar()
    }

    /// The bar and the content variant the module sits in, which keys the modules it embeds.
    #[must_use]
    pub const fn home(&self) -> &BarVariant {
        &self.home
    }

    /// The edge the bar sits on, none for one at the centre.
    #[must_use]
    pub const fn edge(&self) -> Option<Edge> {
        self.edge
    }

    /// Where on its output the surface is anchored.
    #[must_use]
    pub const fn anchor(&self) -> Anchor {
        self.anchor
    }

    /// The size the surface has on the output being rendered.
    #[must_use]
    pub const fn on_screen(&self) -> OnScreenSize {
        self.on_screen
    }

    /// The direction the bar runs, which follows its edge when it has one.
    #[must_use]
    pub const fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// The bar's thickness in pixels, `0` when it is not a measured number of pixels.
    #[must_use]
    pub const fn size(&self) -> u32 {
        self.size
    }
}

/// What `init` is given besides the module's own configuration: the whole configuration and the
/// base bar the module sits in.
#[derive(Debug, Clone, Copy)]
pub struct InitContext<'a> {
    config: &'a Config,
    bar: &'a BarView,
}

impl<'a> InitContext<'a> {
    /// The context of a module in the bar `bar` of `config`.
    #[must_use]
    pub const fn new(config: &'a Config, bar: &'a BarView) -> Self {
        Self { config, bar }
    }

    /// The whole configuration, which the script's `config.root` reads.
    #[must_use]
    pub const fn config(&self) -> &'a Config {
        self.config
    }

    /// The base bar the module sits in, which the script's `bar` describes outside of `render`.
    #[must_use]
    pub const fn bar(&self) -> &'a BarView {
        self.bar
    }
}

/// What one `render` call is for: the monitor, and the bar as it is resolved for that monitor.
#[derive(Debug, Clone, Copy)]
pub struct RenderContext<'a> {
    monitor: &'a MonitorId,
    bar: &'a BarView,
}

impl<'a> RenderContext<'a> {
    /// The context of a render on `monitor` of the bar `bar`.
    #[must_use]
    pub const fn new(monitor: &'a MonitorId, bar: &'a BarView) -> Self {
        Self { monitor, bar }
    }

    /// The monitor being rendered.
    #[must_use]
    pub const fn monitor(&self) -> &'a MonitorId {
        self.monitor
    }

    /// The bar as resolved for the monitor being rendered.
    #[must_use]
    pub const fn bar(&self) -> &'a BarView {
        self.bar
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::{Anchor, Extent, Extents, Placement};
    use cranky_config::domain::{BarOverrides, BarRule, MonitorPatterns};

    #[test]
    fn test_view_of_a_pixel_bar_reads_its_edge_and_thickness() {
        let bar = BarConfig::named(BarName::main())
            .with_edge(Edge::Left)
            .with_size(BarSize::Pixels(42));
        let view = BarView::from_config(&bar);
        assert_eq!(view.edge(), Some(Edge::Left));
        assert_eq!(view.orientation(), Orientation::Vertical);
        assert_eq!(view.size(), 42);
        assert_eq!(view.name(), &BarName::main());
    }

    #[test]
    fn test_auto_size_reads_zero_until_measured() {
        let bar = BarConfig::named(BarName::main()).with_size(BarSize::Auto);
        assert_eq!(BarView::from_config(&bar).size(), 0);
    }

    #[test]
    fn test_view_of_an_unknown_bar_falls_back_to_the_default_edge() {
        let name = BarName::new("ghost").unwrap();
        let view = BarView::in_config(&Config::default(), &name);
        assert_eq!(view, BarView::new(name, Edge::Top, 0));
    }

    #[test]
    fn test_init_context_hands_back_what_it_was_made_with() {
        let config = Config::default();
        let bar = BarView::new(BarName::main(), Edge::Right, 12);
        let ctx = InitContext::new(&config, &bar);
        assert_eq!(ctx.bar(), &bar);
        assert_eq!(
            std::ptr::from_ref(ctx.config()),
            std::ptr::from_ref(&config)
        );
    }

    #[test]
    fn test_render_context_hands_back_what_it_was_made_with() {
        let monitor = MonitorId::new("DP-1");
        let bar = BarView::new(BarName::main(), Edge::Bottom, 30);
        let ctx = RenderContext::new(&monitor, &bar);
        assert_eq!(ctx.monitor(), &monitor);
        assert_eq!(ctx.bar(), &bar);
    }

    #[test]
    fn test_view_on_a_monitor_applies_the_rules_that_match_it() {
        let bottom = BarOverrides::default()
            .with_edge(Edge::Bottom)
            .with_size(BarSize::Pixels(26));
        let rule = BarRule::new(
            MonitorPatterns::new(vec!["eDP-1".to_string()]),
            Some(MonitorFocus::Unfocused),
            bottom,
        )
        .unwrap();
        let bar = BarConfig::named(BarName::main())
            .with_size(BarSize::Pixels(40))
            .with_rules(vec![rule]);
        let laptop = MonitorId::new("eDP-1");
        let desk = MonitorId::new("DP-2");

        let unfocused = BarView::on_monitor(&bar, &laptop, MonitorFocus::Unfocused);
        let focused = BarView::on_monitor(&bar, &laptop, MonitorFocus::Focused);
        let elsewhere = BarView::on_monitor(&bar, &desk, MonitorFocus::Unfocused);

        assert_eq!(unfocused, BarView::new(BarName::main(), Edge::Bottom, 26));
        assert_eq!(focused, BarView::new(BarName::main(), Edge::Top, 40));
        assert_eq!(elsewhere, focused);
    }

    #[test]
    fn a_corner_surface_keeps_its_anchor_and_takes_the_edge_of_its_shape() {
        let placement = Placement::new(
            Anchor::TopRight,
            Extents::new(Extent::Pixels(360), Extent::Auto),
        );

        let view = BarView::from_config(&BarConfig::default().with_placement(placement));

        assert_eq!(view.anchor(), Anchor::TopRight);
        assert_eq!(view.on_screen(), OnScreenSize::Unknown);
        assert_eq!(view.on_screen().width(), None);
    }

    #[test]
    fn a_centred_surface_has_no_edge_and_runs_as_it_is_shaped() {
        let placement = Placement::new(
            Anchor::Center,
            Extents::new(Extent::Pixels(40), Extent::Pixels(600)),
        );

        let view = BarView::from_config(&BarConfig::default().with_placement(placement));

        assert_eq!(view.edge(), None);
        assert_eq!(view.anchor(), Anchor::Center);
        assert_eq!(view.orientation(), Orientation::Vertical);
        assert_eq!(view.size(), 40);
    }
}
