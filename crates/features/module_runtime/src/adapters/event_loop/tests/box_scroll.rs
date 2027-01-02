//! Scrolling a box under the pointer: how far it moves, what takes the scroll, what is forgotten,
//! and that the script is left alone.
use super::fixture::{ChannelEventLoop, Wiring, hub_with_dp1, wired_event_loop};
use crate::domain::RenderServices;
use crate::test_support::{MockCanvasFactory, PortLog, RecordingModulePort};
use cranky_events::core::{
    PointerButton, PointerEvent, ScrollAxis, ScrollDelta, ScrollSource, SurfaceKind,
    SurfaceLifecycleEvent,
};
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::{ChildBounds, FunctionName, MonitorId, SizeConstraint};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::layout_engine::domain::RenderNode;
use cranky_render::styling::adapters::fs_loader::CompositeStyleResolver;
use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
use cranky_render::styling::domain::{ClassNameList, Orientation, StyleSheetName};
use cranky_render::styling::ports::CssParserPort;
use cranky_render::vdom::adapters::DefaultVdomDiffAdapter;
use cranky_render::vdom::domain::{
    ClickHandlers, ElementSelectors, Interactions, NodeKey, PopupSpec, ProgressBar, SliderParams,
    SliderSpec, TextContent, UiAction, VNode,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// Boxes 40 px high with rows of 10 px.
const CSS: &str = ".list { display: flex; flex-direction: column; height: 40px; overflow-y: scroll; } \
    .inner { display: flex; flex-direction: column; height: 20px; overflow-y: auto; } \
    .hidden { display: flex; flex-direction: column; height: 40px; overflow-y: hidden; } \
    .row { height: 10px; }";

type Log = Arc<Mutex<PortLog>>;

fn dp1() -> MonitorId {
    MonitorId::new("DP-1")
}

fn call(name: &str) -> UiAction {
    UiAction::ScriptCall(FunctionName::new(name).into())
}

fn classed(class: &str) -> ElementSelectors {
    ElementSelectors::new(Some(ClassNameList::parse(class).unwrap()), None)
}

fn row_with(interactions: Interactions) -> VNode {
    VNode::new_text(
        TextContent::new("row".to_string()),
        classed("row"),
        interactions,
    )
}

fn rows(count: usize) -> Vec<VNode> {
    std::iter::repeat_with(|| row_with(Interactions::default()))
        .take(count)
        .collect()
}

fn boxed(class: &str, children: Vec<VNode>) -> VNode {
    VNode::new_flex(children, classed(class), Interactions::default())
}

fn port_of(node: VNode) -> RecordingModulePort {
    RecordingModulePort::new(node, vec![])
}

fn render(event_loop: &mut ChannelEventLoop) {
    event_loop.render_all_monitors(&mut HashMap::<MonitorId, TaffyLayoutAdapter>::new());
}

fn styled_services() -> RenderServices<MockCanvasFactory> {
    let name = StyleSheetName::new("test").unwrap();
    let sheet = LightningCssAdapter::new()
        .parse_stylesheet(name, CSS)
        .unwrap();
    RenderServices::new(
        MockCanvasFactory,
        Arc::new(CompositeStyleResolver::new(vec![sheet])),
        Arc::new(DefaultVdomDiffAdapter::new()),
    )
}

/// An event loop showing `node` in a 100x40 bar on DP-1, with the pointer at (5, 5) and the
/// logs of what happened so far cleared.
fn showing(node: VNode) -> (ChannelEventLoop, Wiring, Log) {
    let port = port_of(node);
    let log = port.log();
    let (mut event_loop, wiring) = wired_event_loop(port, hub_with_dp1(1.0));
    event_loop.services = styled_services();
    let rect = Rect::new(Position::new(0, 0), Size::new(100, 40));
    let bounds = ChildBounds::new(rect, SizeConstraint::none());
    wiring
        .layouts
        .send_replace(HashMap::from([(dp1(), bounds)]));
    render(&mut event_loop);
    point(&mut event_loop, SurfaceKind::Bar);
    forget_so_far(&wiring, &log);
    (event_loop, wiring, log)
}

fn forget_so_far(wiring: &Wiring, log: &Log) {
    wiring.surfaces.clear_frames();
    let mut log = log.lock().unwrap();
    log.reset_renders();
    log.take_calls();
    log.take_refreshes();
}

fn point(event_loop: &mut ChannelEventLoop, surface: SurfaceKind) -> bool {
    let pos = Position::new(5, 5);
    let motion = PointerEvent::PointerMotion { surface, pos };
    event_loop.handle_pointer_event(&dp1(), &motion)
}

/// The pointer leaves the bar and comes back to (5, 5), with no motion after.
fn enter_again(event_loop: &mut ChannelEventLoop) {
    let surface = SurfaceKind::Bar;
    let leave = PointerEvent::PointerLeave { surface };
    event_loop.handle_pointer_event(&dp1(), &leave);
    let pos = Position::new(5, 5);
    let enter = PointerEvent::PointerEnter { surface, pos };
    event_loop.handle_pointer_event(&dp1(), &enter);
}

fn turn(event_loop: &mut ChannelEventLoop, turned: (ScrollSource, f64)) -> bool {
    let scroll = PointerEvent::Scroll {
        surface: SurfaceKind::Bar,
        axis: ScrollAxis::Vertical,
        amount: ScrollDelta::new(turned.1),
        source: turned.0,
    };
    event_loop.handle_pointer_event(&dp1(), &scroll)
}

fn wheel(event_loop: &mut ChannelEventLoop, amount: f64) -> bool {
    turn(event_loop, (ScrollSource::Wheel, amount))
}

fn finger(event_loop: &mut ChannelEventLoop, amount: f64) -> bool {
    turn(event_loop, (ScrollSource::Finger, amount))
}

fn bar_tree(event_loop: &ChannelEventLoop) -> &RenderNode {
    event_loop
        .render_pipeline
        .render_trees()
        .get(&dp1())
        .unwrap()
}

/// How far the rows of the box `node` have moved up.
fn scrolled(node: &RenderNode) -> i32 {
    let first = node.children().first().unwrap();
    node.rect().y().saturating_sub(first.rect().y())
}

fn offset(event_loop: &ChannelEventLoop) -> i32 {
    scrolled(bar_tree(event_loop))
}

fn nth_child(node: &RenderNode, index: usize) -> &RenderNode {
    node.children().get(index).unwrap()
}

fn called(log: &Log) -> Vec<String> {
    let calls = log.lock().unwrap().take_calls();
    calls.into_iter().map(|(name, _)| name).collect()
}

/// How many renders, calls and refreshes the script has seen.
fn untouched(log: &Log) -> (usize, usize, usize) {
    let log = log.lock().unwrap();
    (log.renders(), log.calls().len(), log.refreshes().len())
}

#[test]
fn a_wheel_notch_moves_the_rows_60_px_and_paints_without_the_script() {
    let (mut event_loop, wiring, log) = showing(boxed("list", rows(20)));

    wheel(&mut event_loop, 15.0);

    assert_eq!(offset(&event_loop), 60);
    assert_eq!(wiring.surfaces.take_frames().len(), 1);
    assert_eq!(untouched(&log), (0, 0, 0));
}

#[test]
fn a_finger_moves_its_own_amount_and_parts_of_a_pixel_add_up() {
    let (mut event_loop, wiring, _log) = showing(boxed("list", rows(20)));

    finger(&mut event_loop, 0.6);
    assert_eq!(offset(&event_loop), 0);
    assert_eq!(wiring.surfaces.take_frames().len(), 0);

    finger(&mut event_loop, 0.6);
    assert_eq!(offset(&event_loop), 1);

    finger(&mut event_loop, 7.0);
    assert_eq!(offset(&event_loop), 8);
}

#[test]
fn a_box_stops_at_both_ends() {
    let (mut event_loop, wiring, _log) = showing(boxed("list", rows(20)));

    wheel(&mut event_loop, -15.0);
    assert_eq!(offset(&event_loop), 0);
    assert_eq!(wiring.surfaces.take_frames().len(), 0);

    wheel(&mut event_loop, 60.0);
    assert_eq!(offset(&event_loop), 160);

    wheel(&mut event_loop, -15.0);
    assert_eq!(offset(&event_loop), 100);
}

#[test]
fn a_render_keeps_the_offset_inside_the_new_length() {
    let (mut event_loop, _wiring, _log) = showing(boxed("list", rows(20)));
    finger(&mut event_loop, 30.0);

    render(&mut event_loop);
    assert_eq!(offset(&event_loop), 30);

    event_loop.port = Box::new(port_of(boxed("list", rows(5))));
    render(&mut event_loop);
    assert_eq!(offset(&event_loop), 10);
}

fn keyed(key: &str) -> VNode {
    boxed("list", rows(20)).with_key(NodeKey::new(key).unwrap())
}

#[test]
fn a_box_with_another_key_starts_at_the_top() {
    let (mut event_loop, _wiring, _log) = showing(keyed("inbox"));
    finger(&mut event_loop, 30.0);

    event_loop.port = Box::new(port_of(keyed("sent")));
    render(&mut event_loop);

    assert_eq!(offset(&event_loop), 0);
}

#[test]
fn a_hidden_box_and_a_horizontal_scroll_move_nothing() {
    let (mut event_loop, wiring, _log) = showing(boxed("hidden", rows(20)));
    wheel(&mut event_loop, 15.0);
    assert_eq!(offset(&event_loop), 0);
    assert_eq!(wiring.surfaces.take_frames().len(), 0);

    let (mut event_loop, _wiring, _log) = showing(boxed("list", rows(20)));
    let sideways = PointerEvent::Scroll {
        surface: SurfaceKind::Bar,
        axis: ScrollAxis::Horizontal,
        amount: ScrollDelta::new(15.0),
        source: ScrollSource::Wheel,
    };
    event_loop.handle_pointer_event(&dp1(), &sideways);
    assert_eq!(offset(&event_loop), 0);
}

#[test]
fn a_row_with_on_scroll_takes_the_scroll_from_its_box() {
    let handlers = ClickHandlers::new().with_scroll(call("stepped"));
    let mut children = vec![row_with(Interactions::new(Some(handlers), None, None))];
    children.extend(rows(19));
    let (mut event_loop, _wiring, log) = showing(boxed("list", children));

    wheel(&mut event_loop, 15.0);

    assert_eq!(called(&log), ["stepped"]);
    assert_eq!(offset(&event_loop), 0);
}

#[test]
fn a_slider_in_a_box_takes_the_wheel() {
    let (fraction, spec) = SliderSpec::from_script(SliderParams {
        value: Some(10.0),
        on_change: Some(call("changed")),
        ..SliderParams::default()
    });
    let bar = ProgressBar::new(fraction, Orientation::Horizontal).into_slider(spec);
    let slider = VNode::new_progress(bar, classed("row"), Interactions::default());
    let mut children = vec![slider];
    children.extend(rows(19));
    let (mut event_loop, _wiring, log) = showing(boxed("list", children));

    wheel(&mut event_loop, -15.0);

    assert_eq!(called(&log), ["changed"]);
    assert_eq!(offset(&event_loop), 0);
}

#[test]
fn a_box_scrolls_for_a_pointer_that_entered_and_has_not_moved() {
    let (mut event_loop, _wiring, _log) = showing(boxed("list", rows(20)));
    enter_again(&mut event_loop);

    let hovers = wheel(&mut event_loop, 15.0);

    assert_eq!(offset(&event_loop), 60);
    assert!(hovers, "the scroll, not the entry, hovers what is under it");
}

#[test]
fn a_slider_takes_the_wheel_of_a_pointer_that_entered_and_has_not_moved() {
    let (fraction, spec) = SliderSpec::from_script(SliderParams {
        value: Some(10.0),
        on_change: Some(call("changed")),
        ..SliderParams::default()
    });
    let bar = ProgressBar::new(fraction, Orientation::Horizontal).into_slider(spec);
    let slider = VNode::new_progress(bar, classed("row"), Interactions::default());
    let (mut event_loop, _wiring, log) = showing(boxed("list", vec![slider]));
    enter_again(&mut event_loop);

    wheel(&mut event_loop, -15.0);

    assert_eq!(called(&log), ["changed"]);
}

#[test]
fn the_innermost_box_takes_the_scroll_even_at_its_end() {
    let mut children = vec![boxed("inner", rows(3))];
    children.extend(rows(10));
    let (mut event_loop, _wiring, _log) = showing(boxed("list", children));

    wheel(&mut event_loop, 15.0);
    wheel(&mut event_loop, 15.0);

    assert_eq!(scrolled(nth_child(bar_tree(&event_loop), 0)), 10);
    assert_eq!(offset(&event_loop), 0);
}

#[test]
fn a_click_after_a_scroll_reaches_the_row_now_under_the_pointer() {
    let children = (0..6).map(clickable_row).collect();
    let (mut event_loop, _wiring, log) = showing(boxed("list", children));

    finger(&mut event_loop, 20.0);
    let click = PointerEvent::Click {
        surface: SurfaceKind::Bar,
        button: PointerButton::Left,
        pos: Position::new(5, 5),
    };
    event_loop.handle_pointer_event(&dp1(), &click);

    assert_eq!(called(&log), ["row2"]);
}

fn clickable_row(index: usize) -> VNode {
    let handlers = ClickHandlers::from_single(call(&format!("row{index}")));
    row_with(Interactions::new(Some(handlers), None, None))
}

#[test]
fn a_still_pointer_hovers_what_moved_under_it() {
    let (mut event_loop, _wiring, log) = showing(boxed("list", rows(20)));

    assert!(!finger(&mut event_loop, 2.0), "the same row is under it");
    assert!(finger(&mut event_loop, 10.0), "the next row is under it");
    assert_eq!(called(&log), Vec::<String>::new());
}

/// A monitor that goes away takes the positions of its boxes with it (D13).
#[test]
fn a_monitor_that_left_forgets_where_its_boxes_were() {
    let (mut event_loop, _wiring, _log) = showing(boxed("list", rows(20)));
    finger(&mut event_loop, 30.0);
    render(&mut event_loop);
    assert_eq!(offset(&event_loop), 30);

    event_loop.pointer_handler.retain_monitors(&HashSet::new());
    render(&mut event_loop);

    assert_eq!(offset(&event_loop), 0);
}

fn anchor_of(popup_rows: usize) -> VNode {
    let popup = PopupSpec::new(Box::new(boxed("list", rows(popup_rows))));
    row_with(Interactions::default()).with_popup(popup)
}

#[test]
fn a_closed_popup_forgets_where_its_box_was() {
    let (mut event_loop, _wiring, _log) = showing(anchor_of(20));
    scroll_popup(&mut event_loop, 30.0);
    render(&mut event_loop);
    assert_eq!(popup_offset(&event_loop), 30);

    event_loop.handle_lifecycle_event(&dp1(), SurfaceLifecycleEvent::PopupDismissed);
    event_loop.port = Box::new(port_of(anchor_of(21)));
    render(&mut event_loop);

    assert_eq!(popup_offset(&event_loop), 0);
}

fn scroll_popup(event_loop: &mut ChannelEventLoop, amount: f64) {
    point(event_loop, SurfaceKind::Popup);
    let scroll = PointerEvent::Scroll {
        surface: SurfaceKind::Popup,
        axis: ScrollAxis::Vertical,
        amount: ScrollDelta::new(amount),
        source: ScrollSource::Finger,
    };
    event_loop.handle_pointer_event(&dp1(), &scroll);
}

fn popup_offset(event_loop: &ChannelEventLoop) -> i32 {
    let shown = event_loop.popup_render_trees.get(&dp1());
    scrolled(&shown.expect("an open popup").1)
}
