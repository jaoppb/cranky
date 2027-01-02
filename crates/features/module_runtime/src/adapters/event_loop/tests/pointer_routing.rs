//! Which tree a pointer event is hit-tested against, what a dismissed surface forgets, and what
//! the actions it triggers call, send and log.
use super::fixture::{ChannelEventLoop, Wiring, hub_with_dp1, wired_event_loop};
use crate::test_support::{PortLog, RecordingModulePort};
use cranky_events::core::{
    PointerButton, PointerEvent, ScrollAxis, ScrollDelta, SurfaceKind, SurfaceLifecycleEvent,
};
use cranky_events::signals::SignalKind;
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::{FunctionName, MonitorId};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::layout_engine::domain::{NodePath, RenderNode, SurfaceSpace};
use cranky_render::styling::domain::{ComputedStyle, Orientation};
use cranky_render::vdom::domain::{
    ClickHandlers, ElementSelectors, Interactions, ProgressBar, SliderParams, SliderSpec,
    TextContent, UiAction, UiCommand, VNode,
};
use cranky_test_utils::capture_logs;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A 50x20 node at the origin of `surface` running `action` when clicked.
fn clickable(surface: SurfaceSpace, action: UiAction) -> RenderNode {
    RenderNode::Rect {
        path: NodePath::root_in(surface),
        node_key: None,
        rect: Rect::new(Position::new(0, 0), Size::new(50, 20)),
        style: ComputedStyle::default(),
        on_click: Some(ClickHandlers::from_single(action)),
        on_hover: None,
        tooltip: None,
        popup: None,
        panel: None,
    }
}

fn call(name: &str) -> UiAction {
    UiAction::ScriptCall(FunctionName::new(name).into())
}

fn click_on(surface: SurfaceKind) -> PointerEvent {
    PointerEvent::Click {
        surface,
        button: PointerButton::Left,
        pos: Position::new(5, 5),
    }
}

fn dp1() -> MonitorId {
    MonitorId::new("DP-1")
}

/// A port subscribed to time whose 10x10 bar text calls `bar` when clicked.
fn bar_port() -> RecordingModulePort {
    let bar = VNode::new_text(
        TextContent::new("bar".to_string()),
        ElementSelectors::default(),
        Interactions::new(Some(ClickHandlers::from_single(call("bar"))), None, None),
    );
    RecordingModulePort::new(bar, vec![SignalKind::Time])
}

/// An event loop running `port`, rendered once on DP-1, with an open popup calling `popup` and
/// an open panel calling `panel`, and the log of its port.
fn with_three_trees(port: RecordingModulePort) -> (ChannelEventLoop, Wiring, Arc<Mutex<PortLog>>) {
    let log = port.log();
    let (mut event_loop, wiring) = wired_event_loop(port, hub_with_dp1(1.0));
    event_loop.render_all_monitors(&mut HashMap::<MonitorId, TaffyLayoutAdapter>::new());
    let popup = clickable(SurfaceSpace::Popup, call("popup"));
    event_loop.popup_render_trees.insert(dp1(), (None, popup));
    let panel = clickable(SurfaceSpace::Panel, call("panel"));
    event_loop.panel_render_trees.insert(dp1(), (None, panel));
    log.lock().unwrap().reset_renders();
    (event_loop, wiring, log)
}

fn called(log: &Mutex<PortLog>) -> Vec<String> {
    let calls = log.lock().unwrap().take_calls();
    calls.into_iter().map(|(name, _)| name).collect()
}

/// Each surface's pointer events hit-test its own tree, and a call that ran changes the module.
#[test]
fn each_surface_routes_the_pointer_to_its_own_tree() {
    let (mut event_loop, _wiring, log) = with_three_trees(bar_port());
    for (surface, expected) in [
        (SurfaceKind::Bar, "bar"),
        (SurfaceKind::Popup, "popup"),
        (SurfaceKind::Panel, "panel"),
    ] {
        assert!(event_loop.handle_pointer_event(&dp1(), &click_on(surface)));
        assert_eq!(called(&log), [expected]);
    }
    let refreshes = log.lock().unwrap().take_refreshes();
    assert_eq!(refreshes, vec![vec![SignalKind::Time]; 3]);
}

/// A surface with no tree on the monitor changes nothing, and says so in the log.
#[test]
fn a_surface_with_no_tree_changes_nothing_and_is_logged() {
    let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
    let port = RecordingModulePort::new(rect, vec![]);
    let log = port.log();
    let (mut event_loop, _wiring) = wired_event_loop(port, hub_with_dp1(1.0));
    let logs = capture_logs(|| {
        assert!(!event_loop.handle_pointer_event(&dp1(), &click_on(SurfaceKind::Popup)));
    });
    assert_eq!(*log.lock().unwrap(), PortLog::default());
    let target = "cranky_module_runtime::adapters::event_loop::pointer";
    assert!(logs.contains(&format!(
        "DEBUG {target}: Received pointer event in module actor module=42 monitor=DP-1 \
         event=Click {{ surface: Popup, button: Left, pos: Position {{ x: 5, y: 5 }} }}"
    )));
    assert!(logs.contains(&format!(
        "WARN {target}: Received pointer event but no render tree found for monitor module=42 \
         monitor=DP-1"
    )));
}

/// A dismissed panel forgets the panel's tree only and calls its handler with the monitor; a
/// dismissed popup then forgets the popup's.
#[test]
fn a_dismissed_surface_forgets_only_its_own_tree_and_calls_its_handler() {
    let (mut event_loop, _wiring, log) = with_three_trees(bar_port());
    let logs = capture_logs(|| {
        assert!(event_loop.handle_lifecycle_event(&dp1(), SurfaceLifecycleEvent::PanelDismissed));
    });
    assert!(event_loop.popup_render_trees.contains_key(&dp1()));
    assert!(!event_loop.panel_render_trees.contains_key(&dp1()));
    let calls = log.lock().unwrap().take_calls();
    assert_eq!(
        calls,
        [(
            "on_panel_dismiss".to_string(),
            vec!["event=dismiss,monitor=DP-1".to_string()]
        )]
    );
    assert!(logs.contains(
        "DEBUG cranky_module_runtime::adapters::event_loop::pointer: Received surface \
         lifecycle event in module actor module=42 monitor=DP-1 event=PanelDismissed"
    ));

    assert!(event_loop.handle_lifecycle_event(&dp1(), SurfaceLifecycleEvent::PopupDismissed));
    assert!(!event_loop.popup_render_trees.contains_key(&dp1()));
    assert_eq!(called(&log), ["on_popup_dismiss"]);
}

/// A failed call is logged and refreshes nothing: a dismissal still changed the pointer state,
/// a click did not.
#[test]
fn a_failed_call_is_logged_and_refreshes_nothing() {
    let (mut event_loop, _wiring, log) = with_three_trees(bar_port().failing_calls("boom"));
    let logs = capture_logs(|| {
        assert!(event_loop.handle_lifecycle_event(&dp1(), SurfaceLifecycleEvent::PopupDismissed));
        assert!(!event_loop.handle_pointer_event(&dp1(), &click_on(SurfaceKind::Panel)));
    });
    assert_eq!(called(&log), ["on_popup_dismiss", "panel"]);
    assert_eq!(
        log.lock().unwrap().refreshes(),
        Vec::<Vec<SignalKind>>::new()
    );
    assert!(logs.contains(
        "ERROR cranky_module_runtime::adapters::event_loop::pointer: ScriptCall \
         failed: Script evaluation error: boom module=42 func=on_popup_dismiss"
    ));
}

/// A UI action goes to the UI sender and changes nothing in the module.
#[test]
fn a_ui_action_is_sent_to_the_ui_and_changes_nothing() {
    let (mut event_loop, wiring, log) = with_three_trees(bar_port());
    let exec = clickable(
        SurfaceSpace::Popup,
        UiAction::Exec("notify-send hi".to_string()),
    );
    event_loop.popup_render_trees.insert(dp1(), (None, exec));
    assert!(!event_loop.handle_pointer_event(&dp1(), &click_on(SurfaceKind::Popup)));
    let sent: Vec<UiCommand> = wiring.sent.ui_commands.try_iter().collect();
    assert_eq!(sent, [UiCommand::Exec("notify-send hi".to_string())]);
    assert_eq!(*log.lock().unwrap(), PortLog::default());
}

/// A port whose 10x10 bar text calls `scroll` when scrolled.
fn scrolling_port() -> RecordingModulePort {
    let action = Some(call("scroll"));
    let bar = VNode::new_text(
        TextContent::new("bar".to_string()),
        ElementSelectors::default(),
        Interactions::default().with_scroll(action),
    );
    RecordingModulePort::new(bar, vec![])
}

/// A scroll over the element under the pointer calls its function with the monitor, the axis and
/// the signed amount, on the surface the scroll happened on.
#[test]
fn a_scroll_calls_the_script_with_the_monitor_the_axis_and_the_amount() {
    let port = scrolling_port();
    let log = port.log();
    let (mut event_loop, _wiring) = wired_event_loop(port, hub_with_dp1(1.0));
    event_loop.render_all_monitors(&mut HashMap::<MonitorId, TaffyLayoutAdapter>::new());
    let motion = PointerEvent::PointerMotion {
        surface: SurfaceKind::Bar,
        pos: Position::new(2, 2),
    };
    event_loop.handle_pointer_event(&dp1(), &motion);
    let scroll = PointerEvent::Scroll {
        surface: SurfaceKind::Bar,
        axis: ScrollAxis::Horizontal,
        amount: ScrollDelta::new(-2.5),
        source: cranky_events::core::ScrollSource::Wheel,
    };
    assert!(event_loop.handle_pointer_event(&dp1(), &scroll));
    let calls = log.lock().unwrap().take_calls();
    let args = ["amount=-2.5,axis=horizontal,event=scroll,monitor=DP-1"]
        .map(str::to_string)
        .to_vec();
    assert_eq!(calls, [("scroll".to_string(), args)]);
}

/// A port whose bar is a slider at 10 % that calls `changed` on a change.
fn slider_port() -> RecordingModulePort {
    let (fraction, spec) = SliderSpec::from_script(SliderParams {
        value: Some(10.0),
        on_change: Some(call("changed")),
        ..SliderParams::default()
    });
    let bar = ProgressBar::new(fraction, Orientation::Horizontal).into_slider(spec);
    let node = VNode::new_progress(bar, ElementSelectors::default(), Interactions::default());
    RecordingModulePort::new(node, vec![])
}

fn slider_event(
    event: fn(SurfaceKind, PointerButton, Position) -> PointerEvent,
    x: i32,
) -> PointerEvent {
    event(SurfaceKind::Bar, PointerButton::Left, Position::new(x, 4))
}

fn press_at(surface: SurfaceKind, button: PointerButton, pos: Position) -> PointerEvent {
    PointerEvent::ButtonPress {
        surface,
        button,
        pos,
    }
}

fn release_at(surface: SurfaceKind, button: PointerButton, pos: Position) -> PointerEvent {
    PointerEvent::ButtonRelease {
        surface,
        button,
        pos,
    }
}

/// How full the slider the bar of `event_loop` shows on DP-1 is.
fn shown_fraction(event_loop: &ChannelEventLoop) -> f32 {
    let tree = event_loop.render_pipeline.render_trees().get(&dp1());
    tree.and_then(RenderNode::slider)
        .map(|view| view.fraction())
        .expect("a rendered slider")
}

/// A press on a slider calls its function with the monitor, the value under the pointer and
/// `drag`; the slider then shows the dragged value, not the script's, and the release calls it
/// again with `end`, after which the released value stays until the data is refreshed.
#[test]
fn a_slider_press_drag_and_release_call_the_script_and_show_the_dragged_value() {
    let port = slider_port();
    let log = port.log();
    let (mut event_loop, _wiring) = wired_event_loop(port, hub_with_dp1(1.0));
    let mut engines = HashMap::<MonitorId, TaffyLayoutAdapter>::new();
    event_loop.render_all_monitors(&mut engines);
    assert!((shown_fraction(&event_loop) - 0.1).abs() < 1e-4);

    let pressed = event_loop.handle_pointer_event(&dp1(), &slider_event(press_at, 20));
    assert!(pressed, "a press that starts a drag renders again");
    event_loop.render_all_monitors(&mut engines);
    assert!((shown_fraction(&event_loop) - 0.5).abs() < 1e-4);

    event_loop.handle_pointer_event(&dp1(), &slider_event(release_at, 20));
    event_loop.render_all_monitors(&mut engines);
    assert!((shown_fraction(&event_loop) - 0.5).abs() < 1e-4);

    let calls = log.lock().unwrap().take_calls();
    let drag = ["event=slider,monitor=DP-1,phase=drag,value=50"]
        .map(str::to_string)
        .to_vec();
    let end = ["event=slider,monitor=DP-1,phase=end,value=50"]
        .map(str::to_string)
        .to_vec();
    assert_eq!(
        calls,
        [("changed".to_string(), drag), ("changed".to_string(), end)]
    );
}

/// A slider released at 50 % of an event loop that rendered it on DP-1.
fn released_at_half() -> (
    ChannelEventLoop,
    Wiring,
    HashMap<MonitorId, TaffyLayoutAdapter>,
) {
    let (mut event_loop, wiring) = wired_event_loop(slider_port(), hub_with_dp1(1.0));
    let mut engines = HashMap::new();
    event_loop.render_all_monitors(&mut engines);
    event_loop.handle_pointer_event(&dp1(), &slider_event(press_at, 20));
    event_loop.render_all_monitors(&mut engines);
    event_loop.handle_pointer_event(&dp1(), &slider_event(release_at, 20));
    event_loop.render_all_monitors(&mut engines);
    (event_loop, wiring, engines)
}

#[test]
fn a_refresh_of_the_data_lets_go_of_a_released_slider() {
    let (mut event_loop, _wiring, mut engines) = released_at_half();
    assert!((shown_fraction(&event_loop) - 0.5).abs() < 1e-4);
    assert!(event_loop.refresh_for(&[SignalKind::Mpris]));
    event_loop.render_all_monitors(&mut engines);
    assert!((shown_fraction(&event_loop) - 0.1).abs() < 1e-4);
}

/// Each notch steps from what the slider shows, not from the value the script still has.
#[test]
fn wheel_notches_before_a_refresh_add_up() {
    let (mut event_loop, _wiring) = wired_event_loop(slider_port(), hub_with_dp1(1.0));
    let mut engines = HashMap::<MonitorId, TaffyLayoutAdapter>::new();
    event_loop.render_all_monitors(&mut engines);
    event_loop.handle_pointer_event(
        &dp1(),
        &PointerEvent::PointerMotion {
            surface: SurfaceKind::Bar,
            pos: Position::new(20, 4),
        },
    );
    let notch = PointerEvent::Scroll {
        surface: SurfaceKind::Bar,
        axis: ScrollAxis::Vertical,
        amount: ScrollDelta::new(-15.0),
        source: cranky_events::core::ScrollSource::Wheel,
    };
    for shown in [0.11, 0.12, 0.13] {
        event_loop.handle_pointer_event(&dp1(), &notch);
        event_loop.render_all_monitors(&mut engines);
        assert!((shown_fraction(&event_loop) - shown).abs() < 1e-4);
    }
}
