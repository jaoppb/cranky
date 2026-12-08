//! What a render tells the script and the stylesheet about the bar: the render context the port is
//! called with, and the bar pseudo-classes of every element.
use super::fixture::{ChannelEventLoop, Wiring, hub_with_dp1, wired_event_loop};
use crate::domain::RenderServices;
use crate::ports::BarView;
use crate::test_support::{MockCanvasFactory, PortLog, RecordingModulePort};
use cranky_config::domain::{BarConfig, BarSize, BarsConfig, Config};
use cranky_primitives::{BarName, Edge, MonitorId};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::styling::domain::{ComputedStyle, ElementQuery, InheritedStyle, PseudoClass};
use cranky_render::styling::ports::StyleResolverPort;
use cranky_render::vdom::adapters::DefaultVdomDiffAdapter;
use cranky_render::vdom::domain::{ElementSelectors, Interactions, VNode};
use std::collections::HashMap;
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
        let hub = hub_with_dp1(1.0);
        hub.config_tx().send_replace(config_with_main_on(edge, 42));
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
    assert_eq!(before.contexts[0].1.edge(), Edge::Top);
    assert!(
        before
            .pseudo_classes
            .iter()
            .all(|classes| classes.contains(&PseudoClass::Horizontal))
    );
    assert_eq!(after.contexts[0].1.edge(), Edge::Left);
    assert_ne!(after.pseudo_classes.len(), 0, "the move restyled nothing");
    assert!(after.pseudo_classes.iter().all(|classes| {
        classes.contains(&PseudoClass::Edge(Edge::Left)) && classes.contains(&PseudoClass::Vertical)
    }));
}
