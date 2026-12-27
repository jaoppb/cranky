//! What a render tells the script and the stylesheet about the bar: the render context the port is
//! called with, and the bar pseudo-classes of every element.
use super::fixture::{ChannelEventLoop, Wiring, embed, hub_with_dp1, wired_event_loop};
use crate::domain::RenderServices;
use crate::ports::{BarView, OnScreenSize};
use crate::test_support::{MockCanvasFactory, PortLog, RecordingModulePort};
use cranky_config::domain::{
    BarConfig, BarOverrides, BarRule, BarSize, BarsConfig, Config, MonitorPatterns,
};
use cranky_events::signals::{BarSite, HyprlandState, SurfaceSizesMap};
use cranky_events::state::workspaces::MonitorName;
use cranky_primitives::geometry::Size;
use cranky_primitives::{BarName, Edge, LayoutSurface, MonitorFocus, MonitorId};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::styling::adapters::fs_loader::CompositeStyleResolver;
use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
use cranky_render::styling::domain::{
    ComputedStyle, ElementQuery, InheritedStyle, PseudoClass, StyleSheetName,
};
use cranky_render::styling::ports::{CssParserPort, StyleResolverPort};
use cranky_render::vdom::adapters::DefaultVdomDiffAdapter;
use cranky_render::vdom::domain::{ElementSelectors, Interactions, VNode};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

/// Records the bar pseudo-classes of every element it resolves.
#[derive(Default)]
struct BarClassRecorder {
    seen: Mutex<Vec<Vec<PseudoClass>>>,
}

impl StyleResolverPort for BarClassRecorder {
    fn resolve_style(
        &self,
        query: &ElementQuery<'_>,
        _inherited: &InheritedStyle,
    ) -> (ComputedStyle, InheritedStyle) {
        self.seen
            .lock()
            .unwrap()
            .push(query.pseudo_classes().to_vec());
        (ComputedStyle::default(), InheritedStyle::default())
    }
}

/// A configuration whose `main` bar sits on `edge`, `size` pixels thick.
fn config_with_main_on(edge: Edge, size: u32) -> Config {
    let main = BarConfig::named(BarName::main())
        .with_edge(edge)
        .with_size(BarSize::Pixels(size));
    Config::default().with_bars(BarsConfig::new(vec![main]))
}

/// What one render pass told the port, and the pseudo-classes of the elements it styled.
struct Rendered {
    contexts: Vec<(MonitorId, BarView)>,
    pseudo_classes: Vec<Vec<PseudoClass>>,
}

/// A module rendering a rect on DP-1, and what it takes to render it again.
struct Harness {
    event_loop: ChannelEventLoop,
    wiring: Wiring,
    log: Arc<Mutex<PortLog>>,
    resolver: Arc<BarClassRecorder>,
    engines: HashMap<MonitorId, TaffyLayoutAdapter>,
}

impl Harness {
    /// A module of the bar the hub's configuration puts on `edge`.
    fn on_edge(edge: Edge) -> Self {
        Self::with_config(config_with_main_on(edge, 42))
    }

    /// A module of the bar `main` of `config`.
    fn with_config(config: Config) -> Self {
        let hub = hub_with_dp1(1.0);
        hub.config_tx().send_replace(config);
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let port = RecordingModulePort::new(rect, Vec::new());
        let log = port.log();
        let (mut event_loop, wiring) = wired_event_loop(port, hub);
        let resolver = Arc::new(BarClassRecorder::default());
        event_loop.services = RenderServices::new(
            MockCanvasFactory,
            resolver.clone(),
            Arc::new(DefaultVdomDiffAdapter::new()),
        );
        Self {
            event_loop,
            wiring,
            log,
            resolver,
            engines: HashMap::new(),
        }
    }

    /// Renders every monitor and returns what the pass told the port and the stylesheet.
    fn render(&mut self) -> Rendered {
        self.log.lock().unwrap().reset_renders();
        self.event_loop.render_all_monitors(&mut self.engines);
        Rendered {
            contexts: self.log.lock().unwrap().rendered().to_vec(),
            pseudo_classes: std::mem::take(&mut *self.resolver.seen.lock().unwrap()),
        }
    }

    /// Tells the hub that Hyprland focuses `monitor`.
    fn focus(&self, monitor: &str) {
        let state = HyprlandState::new(
            BTreeMap::new(),
            BTreeMap::new(),
            Some(MonitorName::new(monitor)),
        );
        self.wiring.hub.hyprland_tx().send_replace(state);
    }

    /// Moves the hub's `main` bar to `edge`, as a reloaded configuration would.
    fn move_to(&self, edge: Edge) {
        self.wiring
            .hub
            .config_tx()
            .send_replace(config_with_main_on(edge, 42));
    }
}

#[test]
fn test_render_hands_the_port_the_monitor_and_the_bar_of_the_configuration() {
    let rendered = Harness::on_edge(Edge::Left).render();
    assert_eq!(
        rendered.contexts,
        [(
            MonitorId::new("DP-1"),
            BarView::new(BarName::main(), Edge::Left, 42)
        )]
    );
}

#[test]
fn test_elements_of_a_vertical_bar_resolve_with_vertical_and_their_edge() {
    let rendered = Harness::on_edge(Edge::Right).render();
    assert_ne!(rendered.pseudo_classes.len(), 0);
    for classes in rendered.pseudo_classes {
        assert!(classes.contains(&PseudoClass::Vertical), "{classes:?}");
        assert!(
            classes.contains(&PseudoClass::Edge(Edge::Right)),
            "{classes:?}"
        );
        assert!(!classes.contains(&PseudoClass::Horizontal), "{classes:?}");
    }
}

#[test]
fn test_a_bar_moved_to_another_edge_renders_and_styles_accordingly() {
    let mut harness = Harness::on_edge(Edge::Top);
    let before = harness.render();
    harness.move_to(Edge::Left);
    let after = harness.render();
    assert_eq!(before.contexts[0].1.edge(), Some(Edge::Top));
    assert!(
        before
            .pseudo_classes
            .iter()
            .all(|classes| classes.contains(&PseudoClass::Horizontal))
    );
    assert_eq!(after.contexts[0].1.edge(), Some(Edge::Left));
    assert_ne!(after.pseudo_classes.len(), 0, "the move restyled nothing");
    assert!(after.pseudo_classes.iter().all(|classes| {
        classes.contains(&PseudoClass::Edge(Edge::Left)) && classes.contains(&PseudoClass::Vertical)
    }));
}

#[test]
fn test_the_script_is_told_the_surface_size_and_woken_only_when_it_changes() {
    let mut harness = Harness::on_edge(Edge::Top);
    let unknown = harness.render();
    let waits = harness.event_loop.surface_size_changed();
    let site = BarSite::new(BarName::main(), MonitorId::new("DP-1"));
    let sizes = SurfaceSizesMap::from([(site, Size::new(1920, 42))]);
    harness.wiring.hub.surface_sizes_tx().send_replace(sizes);
    let wakes = harness.event_loop.surface_size_changed();
    let known = harness.render();

    assert_eq!(unknown.contexts[0].1.on_screen(), OnScreenSize::Unknown);
    assert_eq!(
        known.contexts[0].1.on_screen(),
        OnScreenSize::Pixels(Size::new(1920, 42))
    );
    assert_eq!((waits, wakes), (false, true));
    assert!(!harness.event_loop.surface_size_changed());
}

/// A bar 42 thick on the top edge whose one rule moves it to the left edge, 30 thick, on the
/// monitors `monitors` names while they have `focus`.
fn config_with_left_rule(monitors: &[&str], focus: Option<MonitorFocus>) -> Config {
    let overrides = BarOverrides::default()
        .with_edge(Edge::Left)
        .with_size(BarSize::Pixels(30));
    let patterns = MonitorPatterns::new(monitors.iter().map(|name| (*name).to_string()).collect());
    let rule = BarRule::new(patterns, focus, overrides).unwrap();
    let main = BarConfig::named(BarName::main())
        .with_size(BarSize::Pixels(42))
        .with_rules(vec![rule]);
    Config::default().with_bars(BarsConfig::new(vec![main]))
}

#[test]
fn test_a_monitor_rule_gives_the_script_and_the_stylesheet_the_resolved_bar() {
    let mut harness = Harness::with_config(config_with_left_rule(&["DP-1"], None));

    let rendered = harness.render();

    assert_eq!(
        rendered.contexts,
        [(
            MonitorId::new("DP-1"),
            BarView::new(BarName::main(), Edge::Left, 30)
        )]
    );
    assert_ne!(rendered.pseudo_classes.len(), 0);
    for classes in rendered.pseudo_classes {
        assert!(classes.contains(&PseudoClass::Vertical), "{classes:?}");
        assert!(
            classes.contains(&PseudoClass::Edge(Edge::Left)),
            "{classes:?}"
        );
    }
}

#[test]
fn test_a_rule_for_another_monitor_leaves_the_bar_as_configured() {
    let mut harness = Harness::with_config(config_with_left_rule(&["HDMI-A-1"], None));

    let rendered = harness.render();

    assert_eq!(
        rendered.contexts[0].1,
        BarView::new(BarName::main(), Edge::Top, 42)
    );
    for classes in rendered.pseudo_classes {
        assert!(classes.contains(&PseudoClass::Horizontal), "{classes:?}");
    }
}

#[test]
fn test_a_focus_rule_applies_while_the_monitor_loses_the_focus_and_lifts_when_it_gains_it() {
    let mut harness =
        Harness::with_config(config_with_left_rule(&[], Some(MonitorFocus::Unfocused)));
    let before = harness.render().contexts[0].1.edge();
    harness.focus("HDMI-A-1");
    let away = harness.render().contexts[0].1.edge();
    harness.focus("DP-1");
    let back = harness.render().contexts[0].1.edge();

    assert_eq!(
        (before, away, back),
        (Some(Edge::Top), Some(Edge::Left), Some(Edge::Top))
    );
}

/// Records whether a `bar` rule matched each element it resolves.
struct BarRuleRecorder {
    sheets: CompositeStyleResolver,
    matched: Mutex<Vec<bool>>,
}

impl StyleResolverPort for BarRuleRecorder {
    fn resolve_style(
        &self,
        query: &ElementQuery<'_>,
        inherited: &InheritedStyle,
    ) -> (ComputedStyle, InheritedStyle) {
        let resolved = self.sheets.resolve_style(query, inherited);
        self.matched
            .lock()
            .unwrap()
            .push(resolved.0.background().is_some());
        resolved
    }
}

/// Which elements of a module's one-rect tree a `bar` rule matched, embedded or not as `place`
/// leaves it.
fn matched_by_bar(place: impl FnOnce(ChannelEventLoop) -> ChannelEventLoop) -> Vec<bool> {
    let sheet = LightningCssAdapter::new()
        .parse_stylesheet(
            StyleSheetName::new("bar").unwrap(),
            "bar { background-color: #ffffff; }",
        )
        .unwrap();
    let resolver = Arc::new(BarRuleRecorder {
        sheets: CompositeStyleResolver::new(vec![sheet]),
        matched: Mutex::default(),
    });
    let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
    let port = RecordingModulePort::new(rect, Vec::new());
    let (event_loop, _wiring) = wired_event_loop(port, hub_with_dp1(1.0));
    let mut event_loop = place(event_loop);
    event_loop.services = RenderServices::new(
        MockCanvasFactory,
        resolver.clone(),
        Arc::new(DefaultVdomDiffAdapter::new()),
    );
    event_loop.render_all_monitors(&mut HashMap::<_, TaffyLayoutAdapter>::new());
    std::mem::take(&mut *resolver.matched.lock().unwrap())
}

#[test]
fn test_a_bar_rule_styles_the_root_module_of_a_bar() {
    assert_eq!(matched_by_bar(|event_loop| event_loop), [true]);
}

#[test]
fn test_a_bar_rule_leaves_an_embedded_module_alone() {
    let embedded = matched_by_bar(|event_loop| embed(event_loop, LayoutSurface::Bar));
    assert_eq!(embedded, [false]);
}
