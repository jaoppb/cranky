//! `wl_pointer` event handling: routes each event to the module under the pointer, including
//! children composited into a floating surface's buffer.
//!
//! Every event re-routes the current position, so `pointer_target` always names whoever last got a
//! `PointerEnter`; crossings between the popup's own area and a child are synthesized as
//! `PointerLeave`/`PointerEnter` pairs. While a button is held, routing is frozen instead.
//!
//! Pointer buttons and scrolling run under an emulated implicit grab: a composited child has no
//! surface of its own for the compositor's implicit grab to hold, so while any button is held the
//! target is frozen here instead.
use super::bar_dismiss::press_outside;
use super::cursor::cursor_left;
use super::state::WaylandState;
use crate::composite::{Hit, PointerTarget, crossing};
use cranky_events::core::{
    InteractionEvent, PointerButton, PointerEvent, PointerSerial, ScrollAxis, ScrollDelta,
    ScrollSource, SurfaceKind,
};
use cranky_primitives::geometry::Position;
use cranky_render::layout_engine::domain::FloatingKind;
use wayland_client::WEnum;
use wayland_client::protocol::wl_pointer;
use wayland_client::protocol::wl_surface::WlSurface;

fn f64_to_i32(val: f64) -> i32 {
    i32::try_from(cranky_primitives::numeric::f64_to_i64(val)).unwrap_or(0)
}

/// The scale of the bar `kind`'s owner is in, on its target monitor; 1 when there is none.
fn floating_scale(state: &WaylandState, kind: &FloatingKind) -> i32 {
    let (FloatingKind::Popup(target) | FloatingKind::Panel(target)) = kind else {
        return 1;
    };
    state
        .bar_on(target.bar(), target.monitor_id())
        .map_or(1, |bar| bar.scale)
}

/// The module that logical `pos` on `surface` addresses, with the position
/// it sees: a composited child gets child-local coordinates, anything else
/// is the surface's own `surface_to_id` entry with `pos` unchanged.
pub(super) fn route(
    state: &WaylandState,
    surface: &WlSurface,
    pos: Position,
) -> Option<(PointerTarget, Position)> {
    let child = state
        .floating_surfaces
        .iter()
        .find(|(_, floating)| &floating.surface == surface)
        // Tooltips get no pointer routing, composited children included.
        .filter(|(kind, _)| !matches!(kind, FloatingKind::Tooltip))
        .and_then(|(kind, floating)| floating.children.hit(floating_scale(state, kind), pos));
    let child = child.or_else(|| bar_layer_under(state, surface, pos));
    if let Some(child) = child {
        let target = (child.module_id, child.monitor_id, SurfaceKind::Bar);
        return Some((target, child.local));
    }
    let target = state.surface_to_id.get(surface)?;
    Some((target.clone(), pos))
}

/// The module composited into the bar whose layer surface is `surface`, if one is under `pos`.
fn bar_layer_under(state: &WaylandState, surface: &WlSurface, pos: Position) -> Option<Hit> {
    let bar = state.bars.iter().find(|bar| &bar.surface == surface)?;
    bar.canvas.children.hit(bar.scale, pos)
}

pub(super) fn send(state: &WaylandState, target: &PointerTarget, event: PointerEvent) {
    let (id, monitor, _) = target;
    tracing::debug!(module = %id, monitor = %monitor, ?event, "Forwarding pointer event");
    state
        .hub
        .pointer_router()
        .send(*id, (monitor.clone(), InteractionEvent::Pointer(event)));
}

/// The pointer's surface-local logical position.
pub(super) fn pointer_pos(state: &WaylandState) -> Position {
    let (x, y) = state.pointer_pos;
    Position::new(f64_to_i32(x), f64_to_i32(y))
}

/// Routes the current pointer position, sending `PointerLeave` to the old
/// target and `PointerEnter` to the new one when they differ. Returns the
/// new target with its local position.
pub(super) fn retarget(state: &mut WaylandState) -> Option<(PointerTarget, Position)> {
    let pos = pointer_pos(state);
    let next = state
        .pointer_surface
        .as_ref()
        .and_then(|surface| route(state, surface, pos));
    let next_target = next.as_ref().map(|(target, _)| target);
    let cross = crossing(state.pointer_target.as_ref(), next_target);
    if let Some(old) = &cross.leave {
        send(state, old, PointerEvent::PointerLeave { surface: old.2 });
    }
    if let Some(new) = &cross.enter {
        let local = next.as_ref().map_or(pos, |(_, local)| *local);
        let surface = new.2;
        send(
            state,
            new,
            PointerEvent::PointerEnter {
                surface,
                pos: local,
            },
        );
    }
    state.pointer_target = next_target.cloned();
    next
}

/// Whether `target` is a composited child rather than the pointer surface's
/// own module.
fn is_composite_child(state: &WaylandState, target: &PointerTarget) -> bool {
    let own = state
        .pointer_surface
        .as_ref()
        .and_then(|surface| state.surface_to_id.get(surface));
    own != Some(target)
}

/// Retargets after an Enter not driven by motion (`wl_pointer.enter`, the end
/// of a grab). A newly entered composite child also gets a Motion, its only
/// source for the entry position; any other target gets just the
/// `PointerEnter`, exactly as before compositing.
pub(super) fn retarget_entering(state: &mut WaylandState) {
    let before = state.pointer_target.clone();
    if let Some((target, pos)) = retarget(state)
        && before.as_ref() != Some(&target)
        && is_composite_child(state, &target)
    {
        let surface = target.2;
        send(state, &target, PointerEvent::PointerMotion { surface, pos });
    }
}

/// A new Enter at surface-local `position` means the compositor ended any
/// implicit grab.
pub(super) fn handle_pointer_enter(
    state: &mut WaylandState,
    surface: &WlSurface,
    position: (f64, f64),
) {
    let (surface_x, surface_y) = position;
    tracing::debug!(surface_x, surface_y, "wl_pointer Enter");
    state.pointer_grab.cancel();
    state.pointer_surface = Some(surface.clone());
    state.pointer_pos = position;
    retarget_entering(state);
}

/// Motion to surface-local `position`: while a button is held, it goes to the
/// grabbed target relative to its press-time origin; otherwise it retargets
/// first.
pub(super) fn handle_pointer_motion(state: &mut WaylandState, position: (f64, f64)) {
    state.pointer_pos = position;
    if let Some((target, pos)) = route_pointer(state) {
        let surface = target.2;
        send(state, &target, PointerEvent::PointerMotion { surface, pos });
    }
}

/// A Leave during a hold also ends the grab: the grabbed target gets its
/// `PointerLeave` once, and the next Enter routes from scratch.
pub(super) fn handle_pointer_leave(state: &mut WaylandState) {
    tracing::debug!("wl_pointer Leave");
    cursor_left(state);
    state.pointer_grab.cancel();
    state.pointer_surface = None;
    leave_pointer_target(state);
}

/// Sends `PointerLeave` to the pointer target, if any, which is then
/// cleared.
fn leave_pointer_target(state: &mut WaylandState) {
    if let Some(target) = state.pointer_target.take() {
        let surface = target.2;
        send(state, &target, PointerEvent::PointerLeave { surface });
    }
}

/// The frozen target with the pointer relative to its press-time origin.
fn grabbed(state: &WaylandState) -> Option<(PointerTarget, Position)> {
    let pos = state.pointer_grab.local(pointer_pos(state));
    state.pointer_target.clone().map(|target| (target, pos))
}

/// Where a pointer event at the current position goes: the grabbed target
/// while a button is held, else whatever it retargets to.
pub(super) fn route_pointer(state: &mut WaylandState) -> Option<(PointerTarget, Position)> {
    if state.pointer_grab.is_active() {
        grabbed(state)
    } else {
        retarget(state)
    }
}

/// The first press retargets and freezes; later presses join the grab.
fn press(state: &mut WaylandState, button: u32) {
    if !state.pointer_grab.is_active() {
        let pos = pointer_pos(state);
        let local = retarget(state).map_or(pos, |(_, local)| local);
        let origin = Position::new(
            pos.x().saturating_sub(local.x()),
            pos.y().saturating_sub(local.y()),
        );
        state.pointer_grab.begin(origin);
    }
    state.pointer_grab.hold(button);
    if let Some((target, pos)) = grabbed(state) {
        let (surface, button) = (target.2, PointerButton::from_raw(button));
        send(
            state,
            &target,
            PointerEvent::ButtonPress {
                surface,
                button,
                pos,
            },
        );
    }
}

/// Release + click go to the frozen target; the last held button's release
/// then unfreezes and retargets at the current position. A release with no
/// grab at all (pressed before the pointer arrived) routes normally.
fn release(state: &mut WaylandState, button: u32) {
    let frozen = state.pointer_grab.is_active();
    let ended = state.pointer_grab.release(button);
    let routed = if frozen {
        grabbed(state)
    } else {
        retarget(state)
    };
    if let Some(routed) = routed {
        send_release_and_click(state, routed, PointerButton::from_raw(button));
    }
    if ended {
        retarget_entering(state);
    }
}

/// Sends `ButtonRelease` then `Click` of `button` to the target `routed`
/// names, at its position.
fn send_release_and_click(
    state: &WaylandState,
    routed: (PointerTarget, Position),
    button: PointerButton,
) {
    let (target, pos) = routed;
    let surface = target.2;
    send(
        state,
        &target,
        PointerEvent::ButtonRelease {
            surface,
            button,
            pos,
        },
    );
    send(
        state,
        &target,
        PointerEvent::Click {
            surface,
            button,
            pos,
        },
    );
}

/// Records a button event's serial: `xdg_popup.grab` needs it even when
/// nothing is hit.
pub(super) fn record_button_serial(state: &mut WaylandState, serial: u32) {
    tracing::debug!(serial, "wl_pointer Button serial");
    state.last_button_serial = Some(PointerSerial::new(serial));
}

/// Handles a press or release; its serial is recorded apart, by
/// `record_button_serial`.
pub(super) fn handle_pointer_button(
    state: &mut WaylandState,
    button: u32,
    button_state: WEnum<wl_pointer::ButtonState>,
) {
    tracing::debug!(button, ?button_state, "wl_pointer Button");
    press_or_release(state, button, button_state);
}

/// Presses or releases `button` as `button_state` says; an unknown state
/// does nothing.
fn press_or_release(
    state: &mut WaylandState,
    button: u32,
    button_state: WEnum<wl_pointer::ButtonState>,
) {
    match button_state {
        WEnum::Value(wl_pointer::ButtonState::Pressed) => {
            if !press_on_backdrop(state) {
                note_press_on_bar(state);
                press(state, button);
            }
        }
        WEnum::Value(wl_pointer::ButtonState::Released) => {
            release(state, button);
            state.dismiss_noted_bars();
        }
        _ => {}
    }
}

/// Notes a press on a surface of one of our bars for `click_other_bar`, which acts once the
/// press's click was sent.
fn note_press_on_bar(state: &mut WaylandState) {
    if let Some(surface) = state.pointer_surface.clone() {
        state.note_press_on_bar(&surface);
    }
}

/// Dismisses the bar whose backdrop the pointer is over, if it is over one; whether it was. Only
/// a press counts: on Hyprland the release after a popup's grab ends is all the backdrop gets.
fn press_on_backdrop(state: &mut WaylandState) -> bool {
    let Some(index) = state
        .pointer_surface
        .as_ref()
        .and_then(|surface| state.backdrop_bar(surface))
    else {
        return false;
    };
    press_outside(state, index);
    true
}

pub(super) fn handle_pointer_axis(
    state: &mut WaylandState,
    axis: WEnum<wl_pointer::Axis>,
    value: f64,
) {
    tracing::debug!(?axis, value, "wl_pointer Axis");
    let Some((target, _)) = route_pointer(state) else {
        return;
    };
    let (surface, amount) = (target.2, ScrollDelta::new(value));
    let source = state.pointer.scroll_source;
    send(
        state,
        &target,
        PointerEvent::Scroll {
            surface,
            axis: scroll_axis(axis),
            amount,
            source,
        },
    );
}

/// What a `wl_pointer` axis source turns a scroll with: a wheel, or else a finger.
pub(super) const fn scroll_source(source: WEnum<wl_pointer::AxisSource>) -> ScrollSource {
    match source {
        WEnum::Value(wl_pointer::AxisSource::Finger | wl_pointer::AxisSource::Continuous) => {
            ScrollSource::Finger
        }
        _ => ScrollSource::Wheel,
    }
}

/// The scroll axis of a `wl_pointer` axis: vertical, or else horizontal.
const fn scroll_axis(axis: WEnum<wl_pointer::Axis>) -> ScrollAxis {
    match axis {
        WEnum::Value(wl_pointer::Axis::VerticalScroll) => ScrollAxis::Vertical,
        _ => ScrollAxis::Horizontal,
    }
}

#[cfg(test)]
mod dispatch_pointer_tests {
    use super::*;
    use crate::adapters::wayland::dispatch_pointer::{handle_pointer_button, record_button_serial};
    use crate::adapters::wayland::tests::fixture::pointer::{
        CHILD, LEFT, OWNER, PRESSED, RELEASED, bar, bar_module, child, clicks, drain, enter, leave,
        motion, owner, popup,
    };
    use crate::adapters::wayland::tests::fixture::{Fake, popup_kind};
    use cranky_config::domain::Paint;
    use cranky_primitives::{ModuleId, MonitorId};

    #[test]
    fn dispatch_pointer_enter_on_owner_area_sends_only_enter() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (1.0, 1.0));
        assert_eq!(drain(&mut rx), vec![owner(enter(SurfaceKind::Popup, 1, 1))]);
    }

    #[test]
    fn dispatch_pointer_enter_on_child_sends_enter_then_local_motion() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        assert_eq!(
            drain(&mut rx),
            vec![
                child(enter(SurfaceKind::Bar, 1, 1)),
                child(motion(SurfaceKind::Bar, 1, 1))
            ]
        );
    }

    #[test]
    fn dispatch_pointer_owner_area_to_child_crosses() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (1.0, 1.0));
        drain(&mut rx);
        handle_pointer_motion(&mut state, (11.0, 3.0));
        assert_eq!(
            drain(&mut rx),
            vec![
                owner(leave(SurfaceKind::Popup)),
                child(enter(SurfaceKind::Bar, 1, 1)),
                child(motion(SurfaceKind::Bar, 1, 1)),
            ]
        );
        handle_pointer_motion(&mut state, (12.0, 4.0));
        assert_eq!(drain(&mut rx), vec![child(motion(SurfaceKind::Bar, 2, 2))]);
        handle_pointer_motion(&mut state, (2.0, 2.0));
        assert_eq!(
            drain(&mut rx),
            vec![
                child(leave(SurfaceKind::Bar)),
                owner(enter(SurfaceKind::Popup, 2, 2)),
                owner(motion(SurfaceKind::Popup, 2, 2)),
            ]
        );
    }

    #[test]
    fn dispatch_pointer_leaving_popup_from_child_leaves_child_once() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        drain(&mut rx);
        handle_pointer_leave(&mut state);
        assert_eq!(drain(&mut rx), vec![child(leave(SurfaceKind::Bar))]);
        assert_eq!(state.pointer_target, None);
        handle_pointer_leave(&mut state);
        handle_pointer_motion(&mut state, (11.0, 3.0));
        assert_eq!(drain(&mut rx), vec![]);
    }

    #[test]
    fn dispatch_pointer_route_scales_layers_by_target_monitor_bar() {
        let fake = Fake::new();
        let (state, surface) = popup(&fake, 2);
        let route_id = |x, y| {
            route(&state, &surface, Position::new(x, y))
                .map(|(target, position)| (target.0.value(), position))
        };
        assert_eq!(route_id(13, 5), Some((CHILD, Position::new(3, 3))));
        assert_eq!(route_id(15, 7), Some((OWNER, Position::new(15, 7))));
    }

    #[test]
    fn dispatch_pointer_route_scale_falls_back_to_one_without_bar() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        state.bars.clear();
        let routed = route(&state, &surface, Position::new(13, 5));
        let target = (
            ModuleId::new(CHILD),
            MonitorId::new("DP-1"),
            SurfaceKind::Bar,
        );
        assert_eq!(routed, Some((target, Position::new(3, 3))));
    }

    /// The pre-composite sequence: Enter carries no Motion, and nothing
    /// else changes for a module on its own surface.
    #[test]
    fn dispatch_pointer_bar_module_keeps_legacy_event_sequence() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let surface = bar_module(&fake, &mut state);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (5.0, 6.0));
        handle_pointer_motion(&mut state, (5.0, 6.0));
        record_button_serial(&mut state, 1);
        handle_pointer_button(&mut state, LEFT, PRESSED);
        record_button_serial(&mut state, 2);
        handle_pointer_button(&mut state, LEFT, RELEASED);
        handle_pointer_leave(&mut state);
        let mut expected = vec![
            bar(enter(SurfaceKind::Bar, 5, 6)),
            bar(motion(SurfaceKind::Bar, 5, 6)),
        ];
        expected.extend(clicks(SurfaceKind::Bar, 5, 6).map(bar));
        expected.push(bar(leave(SurfaceKind::Bar)));
        assert_eq!(drain(&mut rx), expected);
    }

    #[test]
    fn dispatch_pointer_enter_new_surface_without_leave_crosses() {
        let fake = Fake::new();
        let (mut state, popup_surface) = popup(&fake, 1);
        let bar_surface = bar_module(&fake, &mut state);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &popup_surface, (11.0, 3.0));
        drain(&mut rx);
        handle_pointer_enter(&mut state, &bar_surface, (4.0, 4.0));
        assert_eq!(
            drain(&mut rx),
            vec![
                child(leave(SurfaceKind::Bar)),
                bar(enter(SurfaceKind::Bar, 4, 4))
            ]
        );
    }

    /// Tooltips never had pointer routing; a layer composited into one must
    /// not grow it.
    #[test]
    fn dispatch_pointer_tooltip_layers_get_no_routing() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 2);
        state.surface_to_id.remove(&surface);
        let floating = state.floating_surfaces.remove(&popup_kind());
        let floating = floating.expect("popup floating surface");
        state
            .floating_surfaces
            .insert(FloatingKind::Tooltip, floating);

        assert_eq!(route(&state, &surface, Position::new(13, 5)), None);
    }
}

#[cfg(test)]
mod dispatch_pointer_button_tests {
    use super::*;
    use crate::adapters::wayland::dispatch_pointer::{
        handle_pointer_enter, handle_pointer_leave, handle_pointer_motion,
    };
    use crate::adapters::wayland::state::WaylandState;
    use crate::adapters::wayland::tests::fixture::pointer::{
        CHILD, Event, LEFT, PRESSED, RELEASED, RIGHT, bar, bar_module, child, clicks, drain, enter,
        leave, motion, owner, popup, press, release,
    };
    use crate::adapters::wayland::tests::fixture::{Fake, popup_kind, solid};
    use cranky_config::domain::Paint;
    use cranky_events::core::{PointerEvent, PointerSerial, ScrollAxis, ScrollDelta, SurfaceKind};
    use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
    use cranky_primitives::{ModuleId, MonitorId, Position};
    use wayland_client::WEnum;
    use wayland_client::protocol::wl_pointer::{Axis, ButtonState};

    fn scroll(surface: SurfaceKind) -> PointerEvent {
        PointerEvent::Scroll {
            surface,
            axis: ScrollAxis::Vertical,
            amount: ScrollDelta::new(2.5),
            source: cranky_events::core::ScrollSource::Wheel,
        }
    }

    fn scroll_down(state: &mut WaylandState) {
        handle_pointer_axis(state, WEnum::Value(Axis::VerticalScroll), 2.5);
    }

    #[test]
    fn dispatch_pointer_button_click_on_child_is_local_to_child() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (13.0, 5.0));
        drain(&mut rx);
        record_button_serial(&mut state, 7);
        handle_pointer_button(&mut state, LEFT, PRESSED);
        record_button_serial(&mut state, 8);
        handle_pointer_button(&mut state, LEFT, RELEASED);
        assert_eq!(
            drain(&mut rx),
            clicks(SurfaceKind::Bar, 3, 3).map(child).to_vec()
        );
        assert_eq!(state.last_button_serial, Some(PointerSerial::new(8)));
    }

    #[test]
    fn dispatch_pointer_button_click_on_owner_area_goes_to_owner() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (5.0, 6.0));
        drain(&mut rx);
        record_button_serial(&mut state, 7);
        handle_pointer_button(&mut state, LEFT, PRESSED);
        record_button_serial(&mut state, 8);
        handle_pointer_button(&mut state, LEFT, RELEASED);
        assert_eq!(
            drain(&mut rx),
            clicks(SurfaceKind::Popup, 5, 6).map(owner).to_vec()
        );
    }

    /// The left button's `button_state` with serial `serial`.
    fn left_button(state: &mut WaylandState, serial: u32, button_state: WEnum<ButtonState>) {
        record_button_serial(state, serial);
        handle_pointer_button(state, LEFT, button_state);
    }

    /// The left release at child-local (`x`, `y`) that ends a grab on the
    /// child, back over the popup owner's own area.
    fn release_back_to_owner(x: i32, y: i32) -> Vec<Event> {
        let mut expected = release(SurfaceKind::Bar, x, y).map(child).to_vec();
        expected.extend([
            child(leave(SurfaceKind::Bar)),
            owner(enter(SurfaceKind::Popup, 2, 2)),
        ]);
        expected
    }

    /// The implicit grab: a drag off the pressed child keeps every event on
    /// the child, relative to its origin, until the release ends it.
    #[test]
    fn dispatch_pointer_button_drag_off_child_stays_on_child() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        drain(&mut rx);
        left_button(&mut state, 7, PRESSED);
        handle_pointer_motion(&mut state, (2.0, 2.0));
        scroll_down(&mut state);
        assert_eq!(
            drain(&mut rx),
            vec![
                child(press(SurfaceKind::Bar, 1, 1)),
                child(motion(SurfaceKind::Bar, -8, 0)),
                child(scroll(SurfaceKind::Bar)),
            ]
        );
        left_button(&mut state, 8, RELEASED);
        assert_eq!(drain(&mut rx), release_back_to_owner(-8, 0));
        handle_pointer_motion(&mut state, (3.0, 2.0));
        assert_eq!(
            drain(&mut rx),
            vec![owner(motion(SurfaceKind::Popup, 3, 2))]
        );
    }

    #[test]
    fn dispatch_pointer_button_release_follows_child_moved_during_hold() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        record_button_serial(&mut state, 7);
        handle_pointer_button(&mut state, LEFT, PRESSED);
        drain(&mut rx);
        if let Some(floating) = state.floating_surfaces.get_mut(&popup_kind()) {
            let (id, monitor) = (ModuleId::new(CHILD), MonitorId::new("DP-1"));
            let smaller = solid(1, 1, [2; 4]);
            floating.children.remember(ModuleFrame::new(
                id,
                monitor,
                PlacedBuffer::new(Position::new(15, 5), smaller),
            ));
        }
        record_button_serial(&mut state, 8);
        handle_pointer_button(&mut state, LEFT, RELEASED);
        let mut expected = release(SurfaceKind::Bar, 1, 1).map(child).to_vec();
        expected.extend([
            child(leave(SurfaceKind::Bar)),
            owner(enter(SurfaceKind::Popup, 11, 3)),
        ]);
        assert_eq!(drain(&mut rx), expected);
    }

    #[test]
    fn dispatch_pointer_button_unmatched_release_neither_panics_nor_freezes() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        drain(&mut rx);
        record_button_serial(&mut state, 7);
        handle_pointer_button(&mut state, LEFT, RELEASED);
        handle_pointer_motion(&mut state, (2.0, 2.0));
        let mut expected = release(SurfaceKind::Bar, 1, 1).map(child).to_vec();
        expected.extend([
            child(leave(SurfaceKind::Bar)),
            owner(enter(SurfaceKind::Popup, 2, 2)),
            owner(motion(SurfaceKind::Popup, 2, 2)),
        ]);
        assert_eq!(drain(&mut rx), expected);
        assert_eq!(state.last_button_serial, Some(PointerSerial::new(7)));
    }

    /// A release of a button that is not held keeps the grab of the one
    /// that is; only the last held button's release ends it.
    #[test]
    fn dispatch_pointer_button_other_release_keeps_grab() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        record_button_serial(&mut state, 7);
        handle_pointer_button(&mut state, LEFT, PRESSED);
        record_button_serial(&mut state, 8);
        handle_pointer_button(&mut state, RIGHT, RELEASED);
        drain(&mut rx);
        handle_pointer_motion(&mut state, (2.0, 2.0));
        assert_eq!(drain(&mut rx), vec![child(motion(SurfaceKind::Bar, -8, 0))]);
        record_button_serial(&mut state, 9);
        handle_pointer_button(&mut state, LEFT, RELEASED);
        let mut expected = release(SurfaceKind::Bar, -8, 0).map(child).to_vec();
        expected.extend([
            child(leave(SurfaceKind::Bar)),
            owner(enter(SurfaceKind::Popup, 2, 2)),
        ]);
        assert_eq!(drain(&mut rx), expected);
    }

    /// A compositor Leave during a hold ends the grab: the grabbed target
    /// gets its Leave once and the next Enter routes from scratch.
    #[test]
    fn dispatch_pointer_button_compositor_leave_ends_grab() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (11.0, 3.0));
        record_button_serial(&mut state, 7);
        handle_pointer_button(&mut state, LEFT, PRESSED);
        drain(&mut rx);
        handle_pointer_leave(&mut state);
        handle_pointer_enter(&mut state, &surface, (2.0, 2.0));
        handle_pointer_motion(&mut state, (3.0, 3.0));
        assert_eq!(
            drain(&mut rx),
            vec![
                child(leave(SurfaceKind::Bar)),
                owner(enter(SurfaceKind::Popup, 2, 2)),
                owner(motion(SurfaceKind::Popup, 3, 3)),
            ]
        );
    }

    #[test]
    fn dispatch_pointer_button_axis_on_bar_module_is_unchanged() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let surface = bar_module(&fake, &mut state);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (5.0, 6.0));
        scroll_down(&mut state);
        let expected = vec![
            bar(enter(SurfaceKind::Bar, 5, 6)),
            bar(scroll(SurfaceKind::Bar)),
        ];
        assert_eq!(drain(&mut rx), expected);
    }

    /// Any axis but the vertical one scrolls horizontally.
    #[test]
    fn dispatch_pointer_button_horizontal_axis_scrolls_horizontally() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let surface = bar_module(&fake, &mut state);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (5.0, 6.0));
        drain(&mut rx);
        handle_pointer_axis(&mut state, WEnum::Value(Axis::HorizontalScroll), 1.5);
        let scroll = PointerEvent::Scroll {
            surface: SurfaceKind::Bar,
            axis: ScrollAxis::Horizontal,
            amount: ScrollDelta::new(1.5),
            source: cranky_events::core::ScrollSource::Wheel,
        };
        assert_eq!(drain(&mut rx), vec![bar(scroll)]);
    }

    #[test]
    fn dispatch_pointer_button_axis_without_target_is_dropped() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let mut rx = state.hub.pointer_router().tap();
        scroll_down(&mut state);
        assert_eq!(drain(&mut rx), vec![]);
    }

    #[test]
    fn dispatch_pointer_button_serial_recorded_without_target() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let mut rx = state.hub.pointer_router().tap();
        record_button_serial(&mut state, 42);
        handle_pointer_button(&mut state, LEFT, PRESSED);
        assert_eq!(state.last_button_serial, Some(PointerSerial::new(42)));
        let unknown = fake.surface();
        handle_pointer_enter(&mut state, &unknown, (1.0, 1.0));
        record_button_serial(&mut state, 43);
        handle_pointer_button(&mut state, LEFT, RELEASED);
        assert_eq!(state.last_button_serial, Some(PointerSerial::new(43)));
        assert_eq!(drain(&mut rx), vec![]);
    }

    #[test]
    fn dispatch_pointer_button_unknown_state_records_the_serial_only() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        handle_pointer_enter(&mut state, &surface, (13.0, 5.0));
        drain(&mut rx);
        record_button_serial(&mut state, 5);
        handle_pointer_button(&mut state, LEFT, WEnum::Unknown(7));
        assert_eq!(drain(&mut rx), Vec::new());
        assert_eq!(state.last_button_serial, Some(PointerSerial::new(5)));
        assert!(!state.pointer_grab.is_active());
    }
}
