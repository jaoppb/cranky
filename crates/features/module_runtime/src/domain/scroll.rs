//! Routes a scroll to the element under the pointer: the wheel event carries no position, so the
//! handler keeps the last one the pointer had on each surface.
use super::pointer_handler::{
    PointerAction, PointerHandler, PointerOutcome, PointerTarget, capture_node_ref,
};
use super::scroll_positions::BoxScroll;
use super::slider_input::{SliderTouch, WheelMove};
use crate::domain::Change;
use crate::ports::{ScriptArgs, ScriptCtx};
use cranky_events::core::{PointerEvent, ScrollAxis, ScrollDelta, ScrollSource, SurfaceKind};
use cranky_primitives::geometry::Position;
use cranky_primitives::{FunctionName, MonitorId};
use cranky_render::layout_engine::domain::RenderNode;
use cranky_render::vdom::domain::{NodeRef, ScriptCall, UiAction};

/// The call of a script function for one scroll: which function, on which monitor, and how far
/// the wheel moved along which axis.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScrollCall {
    call: ScriptCall,
    monitor: MonitorId,
    axis: ScrollAxis,
    amount: ScrollDelta,
}

impl ScrollCall {
    /// The function the scroll calls.
    #[must_use]
    pub(crate) const fn function(&self) -> &FunctionName {
        self.call.function()
    }

    /// What the function receives: a scroll context with the monitor id, the axis name and the
    /// signed amount, then the values bound to the call.
    #[must_use]
    pub(crate) fn args(&self) -> ScriptArgs {
        let axis = match self.axis {
            ScrollAxis::Horizontal => "horizontal",
            ScrollAxis::Vertical => "vertical",
        };
        let ctx = ScriptCtx::scroll(&self.monitor, axis, self.amount.value());
        ScriptArgs::new(ctx, self.call.bound())
    }
}

/// What takes a scroll: a handler of the script, or a box to scroll.
enum Taker<'a> {
    Handler(&'a UiAction),
    Box(NodeRef),
}

/// The first element from the deepest of `hit` up that takes a scroll along `axis`: one with an
/// `on_scroll`, or, on the vertical axis, a scrolling box.
fn taker<'a>(hit: &[&'a RenderNode], axis: ScrollAxis) -> Option<Taker<'a>> {
    hit.iter().enumerate().rev().find_map(|(index, node)| {
        if let Some(action) = node.on_click().and_then(|handlers| handlers.scroll()) {
            return Some(Taker::Handler(action));
        }
        if axis != ScrollAxis::Vertical || !node.is_scroll_box() {
            return None;
        }
        hit.get(..=index).and_then(capture_node_ref).map(Taker::Box)
    })
}

impl PointerHandler {
    /// Keeps where the pointer is on a surface as `event` brings it there or moves it, and forgets
    /// it when it leaves. Hover and press are not touched.
    pub(crate) fn track_position(&mut self, monitor_id: &MonitorId, event: &PointerEvent) {
        match event {
            PointerEvent::PointerEnter { surface, pos }
            | PointerEvent::PointerMotion { surface, pos } => {
                self.remember_position((monitor_id, *surface), *pos);
            }
            PointerEvent::PointerLeave { surface } => {
                self.last_positions.remove(&(monitor_id.clone(), *surface));
            }
            _ => {}
        }
    }

    /// Remembers that the pointer is at `pos` on the surface `spot` names, a monitor and a kind.
    pub(crate) fn remember_position(&mut self, spot: (&MonitorId, SurfaceKind), pos: Position) {
        self.last_positions.insert((spot.0.clone(), spot.1), pos);
    }

    /// What a scroll `event` does: it steps the slider under the last pointer position on its
    /// surface, else calls the nearest element there that has an `on_scroll`. No call when the
    /// pointer has not been seen on the surface, nothing there handles a scroll, or the handler is
    /// not a script call. It never changes which node is hovered or pressed.
    pub(crate) fn scroll_outcome(
        &mut self,
        event: &PointerEvent,
        target: PointerTarget<'_>,
    ) -> PointerOutcome {
        let PointerEvent::Scroll {
            surface,
            axis,
            amount,
            source,
        } = event
        else {
            return PointerOutcome::empty();
        };
        let spot = (target.monitor_id().clone(), *surface);
        let Some(pos) = self.last_positions.get(&spot).copied() else {
            return PointerOutcome::empty();
        };
        let wheel = WheelMove {
            axis: *axis,
            amount: *amount,
        };
        let sliding = self.sliders.scroll(SliderTouch::new(target, pos), wheel);
        sliding.unwrap_or_else(|| element_scroll((target, *surface), pos, (wheel, *source)))
    }
}

/// What the element under `pos` that takes the scroll does with it: call its `on_scroll`, or
/// scroll its box. Nothing when no element takes it or its handler is not a script call.
fn element_scroll(
    spot: (PointerTarget<'_>, SurfaceKind),
    pos: Position,
    turned: (WheelMove, ScrollSource),
) -> PointerOutcome {
    let (target, surface) = spot;
    let (wheel, source) = turned;
    match taker(&target.tree().hit_test(pos), wheel.axis) {
        Some(Taker::Handler(UiAction::ScriptCall(call))) => scroll_call(target, call, wheel),
        Some(Taker::Box(node_ref)) => {
            let spot = (target.monitor_id(), surface);
            let turned = (source, wheel.amount.value());
            PointerOutcome::scrolling(BoxScroll::new(spot, node_ref, turned))
        }
        Some(Taker::Handler(_)) | None => PointerOutcome::empty(),
    }
}

fn scroll_call(target: PointerTarget<'_>, call: &ScriptCall, wheel: WheelMove) -> PointerOutcome {
    let call = ScrollCall {
        call: call.clone(),
        monitor: target.monitor_id().clone(),
        axis: wheel.axis,
        amount: wheel.amount,
    };
    PointerOutcome::new(vec![PointerAction::ScrollCall(call)], Change::Unchanged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::pointer_handler::PointerOutcome;
    use cranky_events::core::PointerEvent;
    use cranky_primitives::FunctionName;
    use cranky_primitives::geometry::{Rect, Size};
    use cranky_render::layout_engine::domain::{NodePath, SurfaceSpace};
    use cranky_render::styling::domain::ComputedStyle;
    use cranky_render::vdom::domain::{ClickHandlers, ScriptValue};

    /// The handlers of an element whose scroll action is `action`.
    fn scrolling(action: UiAction) -> ClickHandlers {
        ClickHandlers::new().with_scroll(action)
    }

    /// A 10x10 rect at (5, 5) with the scroll action `action`.
    fn child(action: Option<UiAction>) -> RenderNode {
        RenderNode::Rect {
            path: NodePath::new(SurfaceSpace::Bar, vec![0]),
            node_key: None,
            rect: Rect::new(Position::new(5, 5), Size::new(10, 10)),
            style: ComputedStyle::default(),
            on_click: action.map(scrolling),
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    /// A 50x20 flex at the origin holding the rect, each with its own scroll action, where `None`
    /// means it has none.
    fn tree(outer: Option<UiAction>, inner: Option<UiAction>) -> RenderNode {
        RenderNode::Flex {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(Position::new(0, 0), Size::new(50, 20)),
            style: ComputedStyle::default(),
            on_click: outer.map(scrolling),
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
            children: vec![child(inner)],
        }
    }

    fn call(name: &str) -> UiAction {
        UiAction::ScriptCall(FunctionName::new(name).into())
    }

    fn dp1() -> MonitorId {
        MonitorId::new("DP-1")
    }

    fn motion(surface: SurfaceKind, x: i32, y: i32) -> PointerEvent {
        PointerEvent::PointerMotion {
            surface,
            pos: Position::new(x, y),
        }
    }

    fn scroll(surface: SurfaceKind, amount: f64) -> PointerEvent {
        PointerEvent::Scroll {
            surface,
            axis: ScrollAxis::Vertical,
            amount: ScrollDelta::new(amount),
            source: cranky_events::core::ScrollSource::Wheel,
        }
    }

    /// The outcome of `events` in order against `tree` on DP-1, the last one's.
    fn run(tree: &RenderNode, events: &[PointerEvent]) -> PointerOutcome {
        let monitor = dp1();
        let mut handler = PointerHandler::new();
        let mut outcome = PointerOutcome::empty();
        for event in events {
            outcome = handler.handle_event(event, PointerTarget::new(&monitor, tree));
        }
        outcome
    }

    fn scroll_call(name: &str, amount: f64) -> PointerAction {
        PointerAction::ScrollCall(ScrollCall {
            call: FunctionName::new(name).into(),
            monitor: dp1(),
            axis: ScrollAxis::Vertical,
            amount: ScrollDelta::new(amount),
        })
    }

    /// A scroll runs the handler of the element under the last pointer position, with the
    /// monitor, the axis and the signed amount, and asks for no render of its own.
    #[test]
    fn a_scroll_calls_the_handler_under_the_last_pointer_position() {
        let tree = tree(Some(call("outer")), Some(call("inner")));
        let events = [
            motion(SurfaceKind::Bar, 8, 8),
            scroll(SurfaceKind::Bar, -15.0),
        ];
        let outcome = run(&tree, &events);
        assert_eq!(outcome.actions(), [scroll_call("inner", -15.0)]);
        assert!(!outcome.has_state_changed());
    }

    /// The pointer entering a surface is enough for a scroll to find its target, and entering by
    /// itself neither hovers nor presses anything.
    #[test]
    fn a_scroll_after_entering_without_motion_reaches_the_element_under_the_entry() {
        let tree = tree(Some(call("outer")), Some(call("inner")));
        let monitor = dp1();
        let target = PointerTarget::new(&monitor, &tree);
        let mut handler = PointerHandler::new();
        let enter = PointerEvent::PointerEnter {
            surface: SurfaceKind::Bar,
            pos: Position::new(8, 8),
        };

        let entered = handler.handle_event(&enter, target);
        assert!(!entered.has_state_changed());
        assert_eq!(handler.hovered_node(&monitor), None);
        assert!(!handler.active.contains_key(&monitor));

        let outcome = handler.handle_event(&scroll(SurfaceKind::Bar, -15.0), target);
        assert_eq!(outcome.actions(), [scroll_call("inner", -15.0)]);
    }

    /// An element without a handler passes the scroll to the nearest ancestor that has one, and
    /// the pointer moving elsewhere moves the target.
    #[test]
    fn a_scroll_bubbles_to_the_nearest_ancestor_with_a_handler() {
        let tree = tree(Some(call("outer")), None);
        let inside = [
            motion(SurfaceKind::Bar, 8, 8),
            scroll(SurfaceKind::Bar, 1.0),
        ];
        assert_eq!(run(&tree, &inside).actions(), [scroll_call("outer", 1.0)]);
        let elsewhere = [
            motion(SurfaceKind::Bar, 40, 15),
            scroll(SurfaceKind::Bar, 1.0),
        ];
        assert_eq!(
            run(&tree, &elsewhere).actions(),
            [scroll_call("outer", 1.0)]
        );
        let outside = [
            motion(SurfaceKind::Bar, 90, 90),
            scroll(SurfaceKind::Bar, 1.0),
        ];
        assert_eq!(run(&tree, &outside).actions(), []);
    }

    /// Elements with no scroll handler ignore the scroll, as before: no call at all.
    #[test]
    fn a_scroll_over_elements_without_a_handler_is_ignored() {
        let tree = tree(None, None);
        let events = [
            motion(SurfaceKind::Bar, 8, 8),
            scroll(SurfaceKind::Bar, 1.0),
        ];
        assert_eq!(run(&tree, &events).actions(), []);
    }

    /// Without a pointer position known for the surface, or after the pointer left it, there is
    /// no element to scroll.
    #[test]
    fn a_scroll_without_a_known_pointer_position_is_ignored() {
        let tree = tree(Some(call("outer")), None);
        assert_eq!(run(&tree, &[scroll(SurfaceKind::Bar, 1.0)]).actions(), []);
        let on_popup = [
            motion(SurfaceKind::Popup, 8, 8),
            scroll(SurfaceKind::Bar, 1.0),
        ];
        assert_eq!(run(&tree, &on_popup).actions(), []);
        let left = [
            motion(SurfaceKind::Bar, 8, 8),
            PointerEvent::PointerLeave {
                surface: SurfaceKind::Bar,
            },
            scroll(SurfaceKind::Bar, 1.0),
        ];
        assert_eq!(run(&tree, &left).actions(), []);
    }

    /// Only a script call can handle a scroll; any other action is ignored.
    #[test]
    fn a_scroll_handler_that_is_not_a_script_call_is_ignored() {
        let tree = tree(Some(UiAction::Exec("true".to_string())), None);
        let events = [
            motion(SurfaceKind::Bar, 8, 8),
            scroll(SurfaceKind::Bar, 1.0),
        ];
        assert_eq!(run(&tree, &events).actions(), []);
    }

    /// The position of a monitor that went away is dropped with it.
    #[test]
    fn retaining_monitors_forgets_the_positions_of_the_others() {
        let mut handler = PointerHandler::new();
        handler.remember_position((&dp1(), SurfaceKind::Bar), Position::new(1, 1));
        handler.retain_monitors(&std::collections::HashSet::new());
        assert!(handler.last_positions.is_empty());
    }

    /// The values a script bound to the call come first, then the monitor, the axis and the amount.
    #[test]
    fn the_values_bound_to_a_scroll_call_come_before_the_runtime_arguments() {
        let call = ScrollCall {
            call: ScriptCall::with_bound(
                FunctionName::new("scrolled"),
                vec![ScriptValue::Text("row".to_owned())],
            ),
            monitor: dp1(),
            axis: ScrollAxis::Horizontal,
            amount: ScrollDelta::new(2.5),
        };
        let args = call.args();
        assert_eq!(args.ctx(), &ScriptCtx::scroll(&dp1(), "horizontal", 2.5));
        assert_eq!(args.bound(), [ScriptValue::Text("row".to_owned())]);
    }
}
