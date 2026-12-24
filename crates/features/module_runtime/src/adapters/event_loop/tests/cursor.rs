//! The cursor a module asks for as the pointer moves over it, and when it asks.
use super::fixture::{ChannelEventLoop, Wiring, hub_with_dp1, wired_event_loop};
use crate::test_support::RecordingModulePort;
use cranky_events::core::{PointerButton, PointerEvent, SurfaceKind};
use cranky_primitives::cursor::CursorShape;
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::{FunctionName, MonitorId};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::layout_engine::domain::{
    DisplayCommand, NodePath, RenderNode, StyledSlider, SurfaceSpace,
};
use cranky_render::styling::domain::{ComputedStyle, Orientation, ProgressValue};
use cranky_render::vdom::domain::{
    ClickHandlers, ElementSelectors, Interactions, SliderRange, SliderSpec, TextContent, UiAction,
    VNode,
};
use std::collections::HashMap;

fn dp1() -> MonitorId {
    MonitorId::new("DP-1")
}

fn exec() -> UiAction {
    UiAction::Exec("true".to_string())
}

fn styled(cursor: Option<CursorShape>) -> ComputedStyle {
    let mut style = ComputedStyle::default();
    if let Some(shape) = cursor {
        style.set_cursor(shape);
    }
    style
}

/// A popup node over `area` as (x, y, width, height).
fn rect(area: (i32, i32, u32, u32), on_click: Option<ClickHandlers>) -> RenderNode {
    RenderNode::Rect {
        path: NodePath::root_in(SurfaceSpace::Popup),
        node_key: None,
        rect: Rect::new(Position::new(area.0, area.1), Size::new(area.2, area.3)),
        style: ComputedStyle::default(),
        on_click,
        on_hover: None,
        tooltip: None,
        popup: None,
        panel: None,
    }
}

/// A popup slider over `area`, declaring `cursor`.
fn slider(
    area: (i32, i32, u32, u32),
    orientation: Orientation,
    (on_change, cursor): (Option<UiAction>, Option<CursorShape>),
) -> RenderNode {
    let spec = SliderSpec::new(SliderRange::default(), on_change);
    let part = ComputedStyle::default;
    RenderNode::Progress {
        path: NodePath::root_in(SurfaceSpace::Popup),
        node_key: None,
        rect: Rect::new(Position::new(area.0, area.1), Size::new(area.2, area.3)),
        value: ProgressValue::new(0.5).unwrap(),
        orientation,
        slider: Some(Box::new(StyledSlider::new(spec, part(), part()))),
        style: styled(cursor),
        on_click: None,
        on_hover: None,
        tooltip: None,
        popup: None,
        panel: None,
    }
}

/// A popup container over `area`, declaring `cursor`.
fn flex(cursor: Option<CursorShape>, children: Vec<RenderNode>) -> RenderNode {
    RenderNode::Flex {
        path: NodePath::root_in(SurfaceSpace::Popup),
        node_key: None,
        rect: Rect::new(Position::new(0, 0), Size::new(200, 100)),
        children,
        style: styled(cursor),
        on_click: None,
        on_hover: None,
        tooltip: None,
        popup: None,
        panel: None,
    }
}

fn on_change() -> UiAction {
    UiAction::ScriptCall(FunctionName::new("set").into())
}

/// An event loop whose open popup is `tree`.
fn with_popup(tree: RenderNode) -> (ChannelEventLoop, Wiring) {
    let text = VNode::new_text(
        TextContent::new("bar".to_string()),
        ElementSelectors::default(),
        Interactions::default(),
    );
    let port = RecordingModulePort::new(text, vec![]);
    let (mut event_loop, wiring) = wired_event_loop(port, hub_with_dp1(1.0));
    event_loop.popup_render_trees.insert(dp1(), (None, tree));
    (event_loop, wiring)
}

/// The shapes asked for since the last call.
fn asked(wiring: &Wiring) -> Vec<CursorShape> {
    wiring
        .sent
        .display
        .try_iter()
        .filter_map(|command| match command {
            DisplayCommand::SetCursor(request) => Some(request.shape()),
            _ => None,
        })
        .collect()
}

/// Delivers `event`; an event that renders asks for the cursor as the render ends, here without
/// rendering, which would drop the popup the test put there.
fn point(event_loop: &mut ChannelEventLoop, event: &PointerEvent) {
    if event_loop.handle_pointer_event(&dp1(), event) {
        event_loop.refresh_cursor();
    }
}

fn motion(x: i32, y: i32) -> PointerEvent {
    PointerEvent::PointerMotion {
        surface: SurfaceKind::Popup,
        pos: Position::new(x, y),
    }
}

/// The shapes asked for as the pointer visits each of `spots` in turn.
fn over(
    event_loop: &mut ChannelEventLoop,
    wiring: &Wiring,
    spots: &[(i32, i32)],
) -> Vec<CursorShape> {
    for (x, y) in spots {
        point(event_loop, &motion(*x, *y));
    }
    asked(wiring)
}

/// Side by side, 20 wide each: a button, a scroll-only box, a horizontal and a vertical slider,
/// and a slider without `on_change`.
fn one_of_each() -> RenderNode {
    let button = rect((0, 0, 20, 10), Some(ClickHandlers::from_single(exec())));
    let wheel_only = rect(
        (20, 0, 20, 10),
        Some(ClickHandlers::new().with_scroll(exec())),
    );
    let draggable = (Some(on_change()), None);
    let across = slider((40, 0, 20, 10), Orientation::Horizontal, draggable.clone());
    let upright = slider((60, 0, 10, 20), Orientation::Vertical, draggable);
    let inert = slider((80, 0, 20, 10), Orientation::Horizontal, (None, None));
    flex(None, vec![button, wheel_only, across, upright, inert])
}

#[test]
fn clickable_and_draggable_elements_are_inferred_and_the_rest_is_the_arrow() {
    let (mut event_loop, wiring) = with_popup(one_of_each());

    let spots = [(5, 5), (25, 5), (45, 5), (65, 5), (85, 5)];

    assert_eq!(
        over(&mut event_loop, &wiring, &spots),
        [
            CursorShape::Pointer,
            CursorShape::Default,
            CursorShape::EwResize,
            CursorShape::NsResize,
            CursorShape::Default,
        ]
    );
}

#[test]
fn a_cursor_the_element_declares_or_inherits_beats_the_inference() {
    let mut button = rect((0, 0, 20, 10), Some(ClickHandlers::from_single(exec())));
    let RenderNode::Rect { style, .. } = &mut button else {
        panic!("rect builds a Rect");
    };
    style.set_cursor(CursorShape::Help);
    let (mut event_loop, wiring) = with_popup(flex(None, vec![button]));

    assert_eq!(
        over(&mut event_loop, &wiring, &[(5, 5)]),
        [CursorShape::Help]
    );
}

#[test]
fn a_request_goes_out_only_when_the_shape_changes() {
    let button = rect((0, 0, 20, 10), Some(ClickHandlers::from_single(exec())));
    let (mut event_loop, wiring) = with_popup(flex(None, vec![button]));

    let spots = [(1, 1), (2, 2), (3, 3), (50, 50), (51, 50), (4, 4)];

    assert_eq!(
        over(&mut event_loop, &wiring, &spots),
        [
            CursorShape::Pointer,
            CursorShape::Default,
            CursorShape::Pointer
        ]
    );
}

#[test]
fn entering_a_surface_asks_again_and_leaving_it_asks_nothing() {
    let button = rect((0, 0, 20, 10), Some(ClickHandlers::from_single(exec())));
    let (mut event_loop, wiring) = with_popup(flex(None, vec![button]));
    let enter = PointerEvent::PointerEnter {
        surface: SurfaceKind::Popup,
        pos: Position::new(5, 5),
    };
    let leave = PointerEvent::PointerLeave {
        surface: SurfaceKind::Popup,
    };

    point(&mut event_loop, &enter.clone());
    point(&mut event_loop, &leave);
    event_loop.refresh_cursor();
    point(&mut event_loop, &enter);

    assert_eq!(asked(&wiring), [CursorShape::Pointer, CursorShape::Pointer]);
}

#[test]
fn a_render_under_a_still_pointer_asks_for_the_new_shape() {
    let button = rect((0, 0, 20, 10), Some(ClickHandlers::from_single(exec())));
    let (mut event_loop, wiring) = with_popup(flex(None, vec![button]));
    point(&mut event_loop, &motion(5, 5));

    let gone = flex(None, vec![]);
    event_loop.popup_render_trees.insert(dp1(), (None, gone));
    event_loop.refresh_cursor();

    assert_eq!(asked(&wiring), [CursorShape::Pointer, CursorShape::Default]);
}

#[test]
fn rendering_every_monitor_asks_for_the_cursor() {
    let text = VNode::new_text(
        TextContent::new("bar".to_string()),
        ElementSelectors::default(),
        Interactions::new(Some(ClickHandlers::from_single(exec())), None, None),
    );
    let port = RecordingModulePort::new(text, vec![]);
    let (mut event_loop, wiring) = wired_event_loop(port, hub_with_dp1(1.0));
    let mut engines = HashMap::<MonitorId, TaffyLayoutAdapter>::new();
    point(
        &mut event_loop,
        &PointerEvent::PointerEnter {
            surface: SurfaceKind::Bar,
            pos: Position::new(0, 0),
        },
    );
    assert_eq!(asked(&wiring), []);

    event_loop.render_all_monitors(&mut engines);

    assert_eq!(asked(&wiring), [CursorShape::Pointer]);
}

fn button(x: i32, pressed: PointerEventKind) -> PointerEvent {
    let surface = SurfaceKind::Popup;
    let (button, pos) = (PointerButton::Left, Position::new(x, 5));
    match pressed {
        PointerEventKind::Press => PointerEvent::ButtonPress {
            surface,
            button,
            pos,
        },
        PointerEventKind::Release => PointerEvent::ButtonRelease {
            surface,
            button,
            pos,
        },
    }
}

#[derive(Clone, Copy)]
enum PointerEventKind {
    Press,
    Release,
}

/// The shapes of a drag from the slider over (0, 0) to a spot off it, and back after the release.
fn drag(declared: Option<CursorShape>) -> Vec<CursorShape> {
    let track = slider(
        (0, 0, 40, 10),
        Orientation::Horizontal,
        (Some(on_change()), declared),
    );
    let (mut event_loop, wiring) = with_popup(flex(None, vec![track]));
    point(&mut event_loop, &motion(10, 5));
    point(&mut event_loop, &button(10, PointerEventKind::Press));
    point(&mut event_loop, &motion(150, 50));
    point(&mut event_loop, &button(150, PointerEventKind::Release));
    point(&mut event_loop, &motion(150, 50));
    asked(&wiring)
}

#[test]
fn a_dragged_slider_grabs_wherever_the_pointer_goes() {
    assert_eq!(
        drag(None),
        [
            CursorShape::EwResize,
            CursorShape::Grabbing,
            CursorShape::Default
        ]
    );
}

#[test]
fn a_declared_cursor_also_beats_the_dragging_hand() {
    assert_eq!(
        drag(Some(CursorShape::Crosshair)),
        [CursorShape::Crosshair, CursorShape::Default]
    );
}
