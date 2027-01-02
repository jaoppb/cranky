//! A slider under the pointer.
//!
//! A press sets its value where it lands, moving with the button held drags it, release ends the
//! drag, and the wheel steps it. Each change reaches the slider's `on_change` function as a
//! `SliderCall`.
use super::pointer_handler::{
    PointerAction, PointerHandler, PointerOutcome, PointerTarget, capture_node_ref,
};
use super::slider_hold::SliderHolds;
use crate::domain::Change;
use crate::ports::{ScriptArgs, ScriptCtx};
use cranky_events::core::{PointerButton, ScrollAxis, ScrollDelta};
use cranky_primitives::geometry::{Position, Rect};
use cranky_primitives::numeric::{f64_to_f32, f64_to_i64};
use cranky_primitives::{FunctionName, MonitorId};
use cranky_render::layout_engine::domain::SliderView;
use cranky_render::styling::domain::Orientation;
use cranky_render::vdom::domain::{NodePath, NodeRef, ScriptCall, SliderRange, UiAction};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The shortest time between two `on_change` calls of one drag; the call that ends a drag is not
/// held back by it.
pub(crate) const DRAG_THROTTLE: Duration = Duration::from_millis(50);

/// How far the wheel moves, in the compositor's units, for one step of a slider.
const UNITS_PER_STEP: f64 = 15.0;

/// Why a slider's function is being called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SliderPhase {
    /// The press that started a drag, or the pointer moving during one.
    Drag,
    /// The release that ended a drag, with its final value.
    End,
    /// The wheel stepped the value.
    Scroll,
}

impl SliderPhase {
    /// The name a script sees.
    const fn name(self) -> &'static str {
        match self {
            Self::Drag => "drag",
            Self::End => "end",
            Self::Scroll => "scroll",
        }
    }
}

/// The call of a slider's `on_change` function: on which monitor, with which value and why.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SliderCall {
    call: ScriptCall,
    monitor: MonitorId,
    value: f32,
    phase: SliderPhase,
}

impl SliderCall {
    /// The function to call.
    #[must_use]
    pub(crate) const fn function(&self) -> &FunctionName {
        self.call.function()
    }

    /// What the function receives: a slider context with the monitor id, the value and the phase
    /// name, then the values bound to the call.
    #[must_use]
    pub(crate) fn args(&self) -> ScriptArgs {
        let ctx = ScriptCtx::slider(&self.monitor, f64::from(self.value), self.phase.name());
        ScriptArgs::new(ctx, self.call.bound())
    }
}

/// A slider the pointer is dragging: where it was pressed and what it was pressed at.
#[derive(Debug, Clone)]
struct Drag {
    node: Option<NodeRef>,
    call: ScriptCall,
    range: SliderRange,
    track: Rect,
    orientation: Orientation,
    value: f32,
    last_call: Instant,
}

/// The wheel distance a slider has collected towards its next step, and which slider it is
/// collected on.
#[derive(Debug, Clone)]
struct ScrollSum {
    node: NodePath,
    units: f64,
}

/// What the pointer did at a spot of a monitor's tree.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SliderTouch<'a> {
    target: PointerTarget<'a>,
    pos: Position,
}

impl<'a> SliderTouch<'a> {
    /// The pointer at `pos` on `target`.
    #[must_use]
    pub(crate) const fn new(target: PointerTarget<'a>, pos: Position) -> Self {
        Self { target, pos }
    }

    /// The slider with a script `on_change` at the spot, with that function.
    pub(super) fn slider(&self) -> Option<(SliderView<'a>, &'a ScriptCall)> {
        let hit = self.target.tree().hit_test(self.pos);
        let node = hit.last().copied()?;
        let view = node.slider()?;
        let UiAction::ScriptCall(call) = view.spec().on_change()? else {
            return None;
        };
        Some((view, call))
    }
}

/// A wheel movement: along which axis and how far.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WheelMove {
    pub(crate) axis: ScrollAxis,
    pub(crate) amount: ScrollDelta,
}

/// The sliders being dragged and the wheel distance they collected, per monitor.
#[derive(Debug, Default)]
pub(crate) struct SliderState {
    drags: HashMap<MonitorId, Drag>,
    scrolls: HashMap<MonitorId, ScrollSum>,
    holds: SliderHolds,
}

/// How far along `track` the pointer at `pos` is, 0 to 1 and held inside that; a track with no
/// length is at 0.
fn fraction_at(track: Rect, orientation: Orientation, pos: Position) -> f32 {
    let (offset, length) = match orientation {
        Orientation::Horizontal => (pos.x().saturating_sub(track.x()), track.width()),
        Orientation::Vertical => (
            track
                .y()
                .saturating_add(i32::try_from(track.height()).unwrap_or(i32::MAX))
                .saturating_sub(pos.y()),
            track.height(),
        ),
    };
    if length == 0 {
        return 0.0;
    }
    f64_to_f32((f64::from(offset) / f64::from(length)).clamp(0.0, 1.0))
}

impl SliderState {
    /// How far along its range the slider the pointer drags on `monitor` is, 0 to 1, if there is
    /// one.
    #[must_use]
    pub(crate) fn dragged_fraction(&self, monitor: &MonitorId) -> Option<f32> {
        let drag = self.drags.get(monitor)?;
        Some(drag.range.fraction(drag.value))
    }

    /// The track of the slider the pointer drags on `monitor`, if there is one.
    #[must_use]
    pub(crate) fn dragged_track(&self, monitor: &MonitorId) -> Option<Rect> {
        self.drags.get(monitor).map(|drag| drag.track)
    }

    /// Forgets what the pointer collected or dragged on every monitor not in `live`.
    pub(crate) fn retain_monitors(&mut self, live: &std::collections::HashSet<MonitorId>) {
        self.drags.retain(|id, _| live.contains(id));
        self.scrolls.retain(|id, _| live.contains(id));
        self.holds.retain_monitors(live);
    }

    /// The sliders still showing what they were released or scrolled to.
    pub(crate) const fn holds(&self) -> &SliderHolds {
        &self.holds
    }

    pub(crate) const fn holds_mut(&mut self) -> &mut SliderHolds {
        &mut self.holds
    }

    /// A press at `touch` on a slider with an `on_change`: starts dragging it and sets its value to
    /// the spot. Nothing for any other press.
    pub(crate) fn press(&mut self, touch: SliderTouch<'_>, now: Instant) -> Vec<PointerAction> {
        let Some((view, function)) = touch.slider() else {
            return Vec::new();
        };
        let range = *view.spec().range();
        let track = view.rect();
        let value = range.value_at(fraction_at(track, view.orientation(), touch.pos));
        let drag = Drag {
            node: capture_node_ref(&touch.target.tree().hit_test(touch.pos)),
            call: function.clone(),
            range,
            track,
            orientation: view.orientation(),
            value,
            last_call: now,
        };
        let monitor = touch.target.monitor_id().clone();
        let call = call_of(&drag, &monitor, SliderPhase::Drag);
        self.holds.release(&monitor);
        self.drags.insert(monitor, drag);
        vec![call]
    }

    /// The pointer moving to `pos` of `touch` while a slider is dragged: the value follows it,
    /// even off the track, and `on_change` hears of it at most once per [`DRAG_THROTTLE`]. The
    /// actions, and whether the value moved, which the slider must be painted again for.
    pub(crate) fn motion(
        &mut self,
        touch: SliderTouch<'_>,
        now: Instant,
    ) -> (Vec<PointerAction>, bool) {
        let monitor = touch.target.monitor_id();
        let Some(drag) = self.drags.get_mut(monitor) else {
            return (Vec::new(), false);
        };
        let value = drag
            .range
            .value_at(fraction_at(drag.track, drag.orientation, touch.pos));
        if (value - drag.value).abs() <= f32::EPSILON {
            return (Vec::new(), false);
        }
        drag.value = value;
        if now.saturating_duration_since(drag.last_call) < DRAG_THROTTLE {
            return (Vec::new(), true);
        }
        drag.last_call = now;
        (vec![call_of(drag, monitor, SliderPhase::Drag)], true)
    }

    /// The end of the drag on `monitor`, by a release or the pointer leaving: the final value is
    /// always sent. Nothing when no slider is dragged.
    pub(crate) fn end(&mut self, monitor: &MonitorId) -> Vec<PointerAction> {
        let Some(drag) = self.drags.remove(monitor) else {
            return Vec::new();
        };
        if let Some(node) = drag.node.clone() {
            let held = (node, drag.range.fraction(drag.value), Instant::now());
            self.holds.hold(monitor.clone(), held);
        }
        vec![call_of(&drag, monitor, SliderPhase::End)]
    }

    /// A wheel move over the slider at `touch`: collects it and steps the value once it adds up to
    /// a step. `None` when no slider with an `on_change` is under the pointer, so the scroll goes
    /// where it would have gone; otherwise the outcome, empty while the sum is short of a step.
    pub(crate) fn scroll(
        &mut self,
        touch: SliderTouch<'_>,
        wheel: WheelMove,
    ) -> Option<PointerOutcome> {
        let (view, function) = touch.slider()?;
        let monitor = touch.target.monitor_id();
        let node = touch
            .target
            .tree()
            .hit_test(touch.pos)
            .last()?
            .path()
            .clone();
        let raise = raise_of(view.orientation(), wheel);
        let notches = self.collect((monitor, &node), raise);
        let range = view.spec().range();
        let current = range.value_at(view.fraction());
        let stepped = range.stepped(current, notches);
        if notches == 0 || (stepped - current).abs() <= f32::EPSILON {
            return Some(PointerOutcome::empty());
        }
        self.hold_stepped(touch, range.fraction(stepped));
        Some(scrolled(function, monitor, stepped))
    }

    /// Keeps the slider at `touch` at `fraction` of its range until its data is refreshed.
    fn hold_stepped(&mut self, touch: SliderTouch<'_>, fraction: f32) {
        let Some(node) = capture_node_ref(&touch.target.tree().hit_test(touch.pos)) else {
            return;
        };
        let monitor = touch.target.monitor_id().clone();
        self.holds.hold(monitor, (node, fraction, Instant::now()));
    }

    /// Adds `raise`, the wheel distance that raises the value of the slider at `node`, to what the
    /// monitor collected; the whole steps it adds up to, and the rest is kept. A slider other than
    /// the last one, or a move against the sum, drops the sum first.
    fn collect(&mut self, site: (&MonitorId, &NodePath), raise: f64) -> i16 {
        let (monitor, node) = site;
        let sum = self
            .scrolls
            .entry(monitor.clone())
            .or_insert_with(|| ScrollSum {
                node: node.clone(),
                units: 0.0,
            });
        if &sum.node != node || sum.units * raise < 0.0 {
            sum.node = node.clone();
            sum.units = 0.0;
        }
        sum.units += raise;
        let steps = (sum.units / UNITS_PER_STEP).trunc();
        sum.units = steps.mul_add(-UNITS_PER_STEP, sum.units);
        i16::try_from(f64_to_i64(steps)).unwrap_or(if steps < 0.0 { i16::MIN } else { i16::MAX })
    }
}

/// The outcome of a wheel step that took the slider of `function` on `monitor` to `value`.
fn scrolled(function: &ScriptCall, monitor: &MonitorId, value: f32) -> PointerOutcome {
    let call = SliderCall {
        call: function.clone(),
        monitor: monitor.clone(),
        value,
        phase: SliderPhase::Scroll,
    };
    PointerOutcome::new(vec![PointerAction::SliderCall(call)], Change::Unchanged)
}

/// The distance of `wheel` that raises the value of a slider that runs along `orientation`: up
/// and right raise it, a vertical slider ignores the horizontal axis.
fn raise_of(orientation: Orientation, wheel: WheelMove) -> f64 {
    let amount = wheel.amount.value();
    match (wheel.axis, orientation) {
        (ScrollAxis::Vertical, _) => -amount,
        (ScrollAxis::Horizontal, Orientation::Horizontal) => amount,
        (ScrollAxis::Horizontal, Orientation::Vertical) => 0.0,
    }
}

/// The call of the dragged slider's function with its value now, for `phase`.
fn call_of(drag: &Drag, monitor: &MonitorId, phase: SliderPhase) -> PointerAction {
    PointerAction::SliderCall(SliderCall {
        call: drag.call.clone(),
        monitor: monitor.clone(),
        value: drag.value,
        phase,
    })
}

impl PointerHandler {
    /// A press at `touch`: the pressed node, and a slider under it starts being dragged when the
    /// button is the primary one.
    pub(super) fn press_outcome(
        &mut self,
        touch: SliderTouch<'_>,
        button: PointerButton,
    ) -> PointerOutcome {
        let pressed = self.handle_button_press(touch.target, touch.pos);
        let actions = match button {
            PointerButton::Left => self.sliders.press(touch, Instant::now()),
            _ => Vec::new(),
        };
        let started = !actions.is_empty();
        PointerOutcome::new(actions, Change::from(pressed || started))
    }

    /// A release at `touch`: the pressed node is let go, and a slider being dragged ends with its
    /// final value when the button is the primary one.
    pub(super) fn release_outcome(
        &mut self,
        touch: SliderTouch<'_>,
        button: PointerButton,
    ) -> PointerOutcome {
        let released = self.handle_button_release(touch.target, touch.pos);
        let actions = match button {
            PointerButton::Left => self.sliders.end(touch.target.monitor_id()),
            _ => Vec::new(),
        };
        let ended = !actions.is_empty();
        PointerOutcome::new(actions, Change::from(released || ended))
    }

    /// The pointer moving to `touch`: the hover, and the value of a slider being dragged.
    pub(super) fn motion_outcome(&mut self, touch: SliderTouch<'_>) -> PointerOutcome {
        let (mut actions, hovered) = self.handle_pointer_motion(touch.target, touch.pos);
        let (drag_actions, dragged) = self.sliders.motion(touch, Instant::now());
        actions.extend(drag_actions);
        PointerOutcome::new(actions, Change::from(hovered || dragged))
    }

    /// The pointer leaving the surface of `monitor_id`: hover and press are dropped, and a
    /// slider being dragged ends, as the compositor ends its grab on a leave.
    pub(super) fn leave_outcome(&mut self, monitor_id: &MonitorId) -> PointerOutcome {
        let (mut actions, left) = self.handle_pointer_leave(monitor_id);
        let ended = self.sliders.end(monitor_id);
        let dragged = !ended.is_empty();
        actions.extend(ended);
        PointerOutcome::new(actions, Change::from(left || dragged))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_events::core::{PointerEvent, SurfaceKind};
    use cranky_primitives::geometry::Size;
    use cranky_render::layout_engine::domain::{NodePath, RenderNode, StyledSlider, SurfaceSpace};
    use cranky_render::styling::domain::{ComputedStyle, ProgressValue};
    use cranky_render::vdom::domain::{ScriptValue, SliderSpec};

    fn dp1() -> MonitorId {
        MonitorId::new("DP-1")
    }

    fn changing(name: &str) -> UiAction {
        UiAction::ScriptCall(FunctionName::new(name).into())
    }

    /// A slider over `range` filled to `fraction` that calls `on_change`: 100x10 at (10, 0) when
    /// horizontal, 10x100 at (0, 10) when vertical.
    fn slider(
        orientation: Orientation,
        range: SliderRange,
        on_change: Option<UiAction>,
    ) -> RenderNode {
        let (origin, size) = match orientation {
            Orientation::Horizontal => (Position::new(10, 0), Size::new(100, 10)),
            Orientation::Vertical => (Position::new(0, 10), Size::new(10, 100)),
        };
        RenderNode::Progress {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(origin, size),
            value: ProgressValue::new(range.fraction(40.0)).unwrap(),
            orientation,
            slider: Some(Box::new(StyledSlider::new(
                SliderSpec::new(range, on_change),
                ComputedStyle::default(),
                ComputedStyle::default(),
            ))),
            style: ComputedStyle::default(),
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "{actual} is not {expected}"
        );
    }

    fn percent() -> SliderRange {
        SliderRange::from_script(Some(0.0), Some(100.0), Some(1.0))
    }

    fn horizontal() -> RenderNode {
        slider(
            Orientation::Horizontal,
            percent(),
            Some(changing("on_volume")),
        )
    }

    fn touch<'a>(
        monitor: &'a MonitorId,
        tree: &'a RenderNode,
        spot: (i32, i32),
    ) -> SliderTouch<'a> {
        SliderTouch::new(
            PointerTarget::new(monitor, tree),
            Position::new(spot.0, spot.1),
        )
    }

    fn call(value: f32, phase: SliderPhase) -> PointerAction {
        PointerAction::SliderCall(SliderCall {
            call: FunctionName::new("on_volume").into(),
            monitor: dp1(),
            value,
            phase,
        })
    }

    fn later(start: Instant, millis: u64) -> Instant {
        start.checked_add(Duration::from_millis(millis)).unwrap()
    }

    #[test]
    fn a_press_sets_the_value_where_it_lands_and_starts_a_drag() {
        let (monitor, tree) = (dp1(), horizontal());
        let mut state = SliderState::default();
        let actions = state.press(touch(&monitor, &tree, (60, 5)), Instant::now());
        assert_eq!(actions, [call(50.0, SliderPhase::Drag)]);
        assert_close(state.dragged_fraction(&monitor).unwrap(), 0.5);
    }

    #[test]
    fn a_press_snaps_to_the_step() {
        let (monitor, tree) = (
            dp1(),
            slider(
                Orientation::Horizontal,
                SliderRange::from_script(Some(0.0), Some(100.0), Some(10.0)),
                Some(changing("on_volume")),
            ),
        );
        let mut state = SliderState::default();
        let actions = state.press(touch(&monitor, &tree, (47, 5)), Instant::now());
        assert_eq!(actions, [call(40.0, SliderPhase::Drag)]);
    }

    #[test]
    fn a_vertical_slider_reads_the_press_from_the_bottom_up() {
        let (monitor, tree) = (
            dp1(),
            slider(
                Orientation::Vertical,
                percent(),
                Some(changing("on_volume")),
            ),
        );
        let mut state = SliderState::default();
        let bottom = state.press(touch(&monitor, &tree, (5, 109)), Instant::now());
        assert_eq!(bottom, [call(1.0, SliderPhase::Drag)]);
        state.end(&monitor);
        let top = state.press(touch(&monitor, &tree, (5, 10)), Instant::now());
        assert_eq!(top, [call(100.0, SliderPhase::Drag)]);
    }

    #[test]
    fn a_slider_without_a_script_call_ignores_the_pointer() {
        let monitor = dp1();
        for on_change in [None, Some(UiAction::Exec("true".to_owned()))] {
            let tree = slider(Orientation::Horizontal, percent(), on_change);
            let mut state = SliderState::default();
            assert_eq!(
                state.press(touch(&monitor, &tree, (60, 5)), Instant::now()),
                []
            );
            assert!(state.dragged_fraction(&monitor).is_none());
            let wheel = WheelMove {
                axis: ScrollAxis::Vertical,
                amount: ScrollDelta::new(-30.0),
            };
            assert!(
                state
                    .scroll(touch(&monitor, &tree, (60, 5)), wheel)
                    .is_none()
            );
        }
    }

    #[test]
    fn dragging_follows_the_pointer_off_the_track_and_clamps() {
        let (monitor, tree) = (dp1(), horizontal());
        let (mut state, start) = (SliderState::default(), Instant::now());
        state.press(touch(&monitor, &tree, (60, 5)), start);
        let (actions, moved) = state.motion(touch(&monitor, &tree, (900, 400)), later(start, 100));
        assert_eq!(actions, [call(100.0, SliderPhase::Drag)]);
        assert!(moved);
        let (actions, _) = state.motion(touch(&monitor, &tree, (-300, 400)), later(start, 200));
        assert_eq!(actions, [call(0.0, SliderPhase::Drag)]);
    }

    #[test]
    fn a_drag_holds_a_call_back_within_the_throttle_but_paints_the_pointer() {
        let (monitor, tree) = (dp1(), horizontal());
        let (mut state, start) = (SliderState::default(), Instant::now());
        state.press(touch(&monitor, &tree, (60, 5)), start);
        let (quick, moved) = state.motion(touch(&monitor, &tree, (70, 5)), later(start, 10));
        assert_eq!((quick, moved), (Vec::new(), true));
        assert_close(state.dragged_fraction(&monitor).unwrap(), 0.6);
    }

    #[test]
    fn a_drag_calls_again_after_the_throttle_and_ends_with_the_final_value() {
        let (monitor, tree) = (dp1(), horizontal());
        let (mut state, start) = (SliderState::default(), Instant::now());
        state.press(touch(&monitor, &tree, (60, 5)), start);
        state.motion(touch(&monitor, &tree, (70, 5)), later(start, 10));
        let (waited, _) = state.motion(touch(&monitor, &tree, (80, 5)), later(start, 60));
        assert_eq!(waited, [call(70.0, SliderPhase::Drag)]);
        let (held, _) = state.motion(touch(&monitor, &tree, (85, 5)), later(start, 70));
        assert_eq!(held, []);
        assert_eq!(state.end(&monitor), [call(75.0, SliderPhase::End)]);
        assert!(state.dragged_fraction(&monitor).is_none());
        assert_eq!(state.end(&monitor), []);
    }

    #[test]
    fn motion_that_does_not_change_the_value_is_not_a_change() {
        let (monitor, tree) = (dp1(), horizontal());
        let (mut state, start) = (SliderState::default(), Instant::now());
        state.press(touch(&monitor, &tree, (60, 5)), start);
        let (actions, moved) = state.motion(touch(&monitor, &tree, (60, 90)), later(start, 100));
        assert_eq!((actions, moved), (Vec::new(), false));
        let idle = SliderState::default();
        assert!(idle.dragged_fraction(&monitor).is_none());
    }

    fn handle(
        handler: &mut PointerHandler,
        tree: &RenderNode,
        event: &PointerEvent,
    ) -> PointerOutcome {
        let monitor = dp1();
        handler.handle_event(event, PointerTarget::new(&monitor, tree))
    }

    fn press(button: PointerButton, x: i32) -> PointerEvent {
        PointerEvent::ButtonPress {
            surface: SurfaceKind::Bar,
            button,
            pos: Position::new(x, 5),
        }
    }

    fn release(button: PointerButton, x: i32) -> PointerEvent {
        PointerEvent::ButtonRelease {
            surface: SurfaceKind::Bar,
            button,
            pos: Position::new(x, 5),
        }
    }

    #[test]
    fn the_primary_button_drags_through_the_pointer_handler_and_release_ends_it() {
        let tree = horizontal();
        let mut handler = PointerHandler::new();
        let pressed = handle(&mut handler, &tree, &press(PointerButton::Left, 60));
        assert_eq!(pressed.actions(), [call(50.0, SliderPhase::Drag)]);
        assert!(pressed.has_state_changed());
        let context =
            handler.interaction_context(&dp1(), cranky_primitives::MonitorFocus::from(false));
        assert!(context.dragged_fraction().is_some());
        let released = handle(&mut handler, &tree, &release(PointerButton::Left, 60));
        assert_eq!(released.actions(), [call(50.0, SliderPhase::End)]);
        assert!(released.has_state_changed());
    }

    #[test]
    fn other_buttons_do_not_drag() {
        let tree = horizontal();
        let mut handler = PointerHandler::new();
        for button in [PointerButton::Right, PointerButton::Middle] {
            assert_eq!(
                handle(&mut handler, &tree, &press(button, 60)).actions(),
                []
            );
            assert_eq!(
                handle(&mut handler, &tree, &release(button, 60)).actions(),
                []
            );
        }
    }

    #[test]
    fn the_pointer_leaving_ends_the_drag_with_the_final_value() {
        let tree = horizontal();
        let mut handler = PointerHandler::new();
        handle(&mut handler, &tree, &press(PointerButton::Left, 60));
        let leave = PointerEvent::PointerLeave {
            surface: SurfaceKind::Bar,
        };
        let outcome = handle(&mut handler, &tree, &leave);
        assert_eq!(outcome.actions(), [call(50.0, SliderPhase::End)]);
        assert!(handler.sliders.dragged_fraction(&dp1()).is_none());
    }

    fn wheel(axis: ScrollAxis, amount: f64) -> WheelMove {
        WheelMove {
            axis,
            amount: ScrollDelta::new(amount),
        }
    }

    #[test]
    fn the_wheel_steps_by_the_step_after_fifteen_units_and_carries_the_rest() {
        let (monitor, tree) = (dp1(), horizontal());
        let mut state = SliderState::default();
        let spot = touch(&monitor, &tree, (60, 5));
        let first = state
            .scroll(spot, wheel(ScrollAxis::Vertical, -10.0))
            .unwrap();
        assert_eq!(first.actions(), []);
        let second = state
            .scroll(spot, wheel(ScrollAxis::Vertical, -10.0))
            .unwrap();
        assert_eq!(second.actions(), [call(41.0, SliderPhase::Scroll)]);
        let rest = state
            .scroll(spot, wheel(ScrollAxis::Vertical, -10.0))
            .unwrap();
        assert_eq!(rest.actions(), [call(41.0, SliderPhase::Scroll)]);
        assert!(!second.has_state_changed());
    }

    #[test]
    fn the_wheel_lowers_the_value_downwards_and_drops_a_sum_against_it() {
        let (monitor, tree) = (dp1(), horizontal());
        let mut state = SliderState::default();
        let spot = touch(&monitor, &tree, (60, 5));
        state.scroll(spot, wheel(ScrollAxis::Vertical, -10.0));
        let flipped = state
            .scroll(spot, wheel(ScrollAxis::Vertical, 10.0))
            .unwrap();
        assert_eq!(flipped.actions(), []);
        let down = state
            .scroll(spot, wheel(ScrollAxis::Vertical, 10.0))
            .unwrap();
        assert_eq!(down.actions(), [call(39.0, SliderPhase::Scroll)]);
    }

    #[test]
    fn a_big_wheel_move_steps_several_times_and_stops_at_the_end() {
        let monitor = dp1();
        let tree = slider(
            Orientation::Horizontal,
            SliderRange::from_script(Some(0.0), Some(50.0), Some(5.0)),
            Some(changing("on_volume")),
        );
        let mut state = SliderState::default();
        let spot = touch(&monitor, &tree, (60, 5));
        let outcome = state
            .scroll(spot, wheel(ScrollAxis::Vertical, -60.0))
            .unwrap();
        assert_eq!(outcome.actions(), [call(50.0, SliderPhase::Scroll)]);
        let at_end = slider(
            Orientation::Horizontal,
            SliderRange::from_script(Some(0.0), Some(40.0), Some(5.0)),
            Some(changing("on_volume")),
        );
        let mut other = SliderState::default();
        let none = other
            .scroll(
                touch(&monitor, &at_end, (60, 5)),
                wheel(ScrollAxis::Vertical, -150.0),
            )
            .unwrap();
        assert_eq!(none.actions(), []);
    }

    #[test]
    fn right_raises_a_horizontal_slider() {
        let (monitor, flat) = (dp1(), horizontal());
        let mut state = SliderState::default();
        let spot = touch(&monitor, &flat, (60, 5));
        let right = state
            .scroll(spot, wheel(ScrollAxis::Horizontal, 15.0))
            .unwrap();
        assert_eq!(right.actions(), [call(41.0, SliderPhase::Scroll)]);
    }

    #[test]
    fn a_vertical_slider_ignores_the_horizontal_axis_and_up_raises_it() {
        let monitor = dp1();
        let tall = slider(
            Orientation::Vertical,
            percent(),
            Some(changing("on_volume")),
        );
        let mut state = SliderState::default();
        let spot = touch(&monitor, &tall, (5, 50));
        let ignored = state
            .scroll(spot, wheel(ScrollAxis::Horizontal, 30.0))
            .unwrap();
        assert_eq!(ignored.actions(), []);
        let raised = state
            .scroll(spot, wheel(ScrollAxis::Vertical, -15.0))
            .unwrap();
        assert_eq!(raised.actions(), [call(41.0, SliderPhase::Scroll)]);
    }

    #[test]
    fn a_scroll_over_a_slider_goes_to_the_slider_not_to_its_ancestors_handler() {
        let tree = horizontal();
        let mut handler = PointerHandler::new();
        let moved = PointerEvent::PointerMotion {
            surface: SurfaceKind::Bar,
            pos: Position::new(60, 5),
        };
        handle(&mut handler, &tree, &moved);
        let scrolled = PointerEvent::Scroll {
            surface: SurfaceKind::Bar,
            axis: ScrollAxis::Vertical,
            amount: ScrollDelta::new(-15.0),
            source: cranky_events::core::ScrollSource::Wheel,
        };
        let outcome = handle(&mut handler, &tree, &scrolled);
        assert_eq!(outcome.actions(), [call(41.0, SliderPhase::Scroll)]);
    }

    #[test]
    fn a_slider_call_passes_a_context_with_the_monitor_the_value_and_the_phase() {
        let PointerAction::SliderCall(sent) = call(12.5, SliderPhase::End) else {
            panic!("a slider call");
        };
        assert_eq!(sent.function(), &FunctionName::new("on_volume"));
        assert_eq!(
            sent.args(),
            ScriptArgs::new(ScriptCtx::slider(&dp1(), 12.5, "end"), &[])
        );
    }

    #[test]
    fn the_values_bound_to_a_slider_call_follow_the_context() {
        let sent = SliderCall {
            call: ScriptCall::with_bound(
                FunctionName::new("on_volume"),
                vec![ScriptValue::Text("eDP-1".to_owned()), ScriptValue::Nil],
            ),
            monitor: dp1(),
            value: 3.0,
            phase: SliderPhase::Drag,
        };
        let args = sent.args();
        assert_eq!(args.ctx(), &ScriptCtx::slider(&dp1(), 3.0, "drag"));
        assert_eq!(
            args.bound(),
            [ScriptValue::Text("eDP-1".to_owned()), ScriptValue::Nil]
        );
    }
}
