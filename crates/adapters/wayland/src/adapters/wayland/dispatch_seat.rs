//! Seat input dispatch: the seat's capabilities, the `wl_pointer` events handed to the pointer
//! handlers and the `wl_keyboard` events.
//!
//! The only key acted on is Esc, which closes the popup holding keyboard focus, the same teardown
//! a compositor `PopupDone` triggers, so its nested popups go with it. The compositor only focuses
//! a popup that took an `xdg_popup` grab, so Esc closes those; when the bar holds the focus (or a
//! panel), Esc closes the bar's popups and otherwise asks for the bar to be hidden
//! (`bar_dismiss`). A keyboard `leave` is never acted on.
use super::bar_dismiss::dismiss_bar_of;
use super::cursor::entered_with;
use super::dispatch_pointer::{
    handle_pointer_axis, handle_pointer_button, handle_pointer_leave, handle_pointer_motion,
    record_button_serial, scroll_source,
};
use super::floating_lifecycle::{TeardownCause, teardown_floating};
use super::keyboard::KeymapSource;
use super::state::WaylandState;
use cranky_events::core::ScrollSource;
use cranky_render::layout_engine::domain::FloatingKind;
use wayland_client::protocol::wl_keyboard::{KeyState, WlKeyboard};
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::protocol::{wl_keyboard, wl_pointer, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};

impl Dispatch<WlSeat, ()> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &WlSeat,
        event: wl_seat::Event,
        (): &(),
        _conn: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities { capabilities } = event else {
            return;
        };
        let caps = wayland_client::protocol::wl_seat::Capability::from_bits(capabilities.into())
            .unwrap_or(wayland_client::protocol::wl_seat::Capability::empty());
        if !caps.contains(wl_seat::Capability::Pointer) {
            lose_pointer(state);
        } else if state.pointer.proxy.is_none() {
            state.pointer.proxy = Some(proxy.get_pointer(queue_handle, ()));
        }
        if caps.contains(wl_seat::Capability::Keyboard) {
            state.keyboard.bind(proxy, queue_handle);
        } else {
            state.keyboard.release();
        }
    }
}

/// The seat has no pointer: ends what the last one was doing as if it had left, so no hover or
/// held button outlives it, and lets go of it so that the next one is asked for. wlroots leaves
/// the old object inert.
fn lose_pointer(state: &mut WaylandState) {
    if state.pointer.proxy.is_none() {
        return;
    }
    handle_pointer_leave(state);
    // The press will have no release, so what it noted for one is not to be done.
    state.pointer_grab.take_dismissals();
    state.pointer.release();
}

impl Dispatch<WlPointer, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &WlPointer,
        event: wl_pointer::Event,
        (): &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => entered_with(state, serial, (&surface, (surface_x, surface_y))),
            wl_pointer::Event::Leave { .. } => handle_pointer_leave(state),
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => handle_pointer_motion(state, (surface_x, surface_y)),
            wl_pointer::Event::Button {
                button,
                state: btn_state,
                serial,
                ..
            } => {
                record_button_serial(state, serial);
                handle_pointer_button(state, button, btn_state);
            }
            other => handle_scroll_event(state, &other),
        }
    }
}

/// Handles the events of a pointer's scroll: what turned it, how far, and the end of its frame.
fn handle_scroll_event(state: &mut WaylandState, event: &wl_pointer::Event) {
    match *event {
        wl_pointer::Event::Axis { axis, value, .. } => handle_pointer_axis(state, axis, value),
        wl_pointer::Event::AxisSource { axis_source } => {
            state.pointer.scroll_source = scroll_source(axis_source);
        }
        wl_pointer::Event::Frame => state.pointer.scroll_source = ScrollSource::default(),
        _ => {}
    }
}

impl Dispatch<WlKeyboard, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap {
                format,
                fd: descriptor,
                size,
            } => state
                .keyboard
                .load_keymap(KeymapSource::new(format, descriptor, size)),
            wl_keyboard::Event::Enter { surface, .. } => state.keyboard.set_focus(surface),
            wl_keyboard::Event::Leave { surface, .. } => state.keyboard.forget_focus(&surface),
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(KeyState::Pressed),
                ..
            } => {
                handle_key(state, key);
            }
            _ => {}
        }
    }
}

/// Acts on `code` if it is Esc: closes the focused popup, else what the bar holding the focus
/// closes or hides (see `bar_dismiss`). Returns whether it did anything (the event handler
/// ignores it; tests assert on it).
pub(super) fn handle_key(state: &mut WaylandState, code: u32) -> bool {
    if !state.keyboard.is_escape(code) {
        return false;
    }
    let Some(focus) = state.keyboard.focus().cloned() else {
        return false;
    };
    close_focused_popup(state, &focus) || dismiss_bar_of(state, &focus)
}

/// Closes the popup `focus` is, if it is one. Returns whether it did.
fn close_focused_popup(state: &mut WaylandState, focus: &WlSurface) -> bool {
    let popup = state
        .floating_surfaces
        .iter()
        .find(|(kind, floating)| {
            matches!(kind, FloatingKind::Popup(_)) && &floating.surface == focus
        })
        .map(|(kind, _)| kind.clone());
    let Some(kind) = popup else {
        return false;
    };
    teardown_floating(state, &kind, TeardownCause::External);
    true
}

#[cfg(test)]
mod dispatch_seat_tests {
    use crate::adapters::wayland::keyboard::KeyboardInput;
    use crate::adapters::wayland::state::WaylandState;
    use crate::adapters::wayland::tests::fixture::Fake;
    use crate::adapters::wayland::tests::fixture::pointer::{
        Event, LEFT, PRESSED, RELEASED, child, clicks, drain, enter, leave, motion, popup,
    };
    use cranky_config::domain::Paint;
    use cranky_events::core::{InteractionEvent, PointerEvent, ScrollSource};
    use cranky_events::core::{PointerSerial, ScrollAxis, ScrollDelta, SurfaceKind};
    use wayland_client::WEnum;
    use wayland_client::protocol::wl_pointer::{self, Axis, AxisSource};
    use wayland_client::protocol::wl_seat::Capability;
    use wayland_client::protocol::wl_surface::WlSurface;

    const ESC_EVDEV: u32 = 1;

    #[test]
    fn keyboard_capability_binds_and_its_loss_forgets_the_keyboard() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        state.seat = Some(fake.seat());
        state.keyboard = KeyboardInput::with_escape_code(ESC_EVDEV);
        fake.seat_capabilities(&mut state, Capability::Keyboard | Capability::Pointer);
        assert!(state.pointer.proxy.is_some());
        assert!(state.keyboard.is_escape(ESC_EVDEV));
        fake.seat_capabilities(&mut state, Capability::empty());
        assert!(!state.keyboard.is_escape(ESC_EVDEV));
    }

    #[test]
    fn seat_without_keyboard_binds_none() {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        state.seat = Some(fake.seat());
        state.keyboard = KeyboardInput::with_escape_code(ESC_EVDEV);
        fake.seat_capabilities(&mut state, Capability::Pointer);
        // No keyboard was bound, so losing it has nothing to forget.
        fake.seat_capabilities(&mut state, Capability::empty());
        assert!(state.keyboard.is_escape(ESC_EVDEV));
    }

    /// Delivers `event` through the real `wl_pointer` dispatch handler.
    fn deliver(fake: &Fake, state: &mut WaylandState, event: wl_pointer::Event) {
        let pointer = fake.seat().get_pointer(&fake.queue_handle, ());
        fake.deliver(state, (&pointer, event));
    }

    fn left_button(serial: u32, state: WEnum<wl_pointer::ButtonState>) -> wl_pointer::Event {
        wl_pointer::Event::Button {
            serial,
            time: 0,
            button: LEFT,
            state,
        }
    }

    /// The enter on `surface` at (11, 3), and the leave from it.
    fn crossing(surface: &WlSurface) -> [wl_pointer::Event; 2] {
        let enter = wl_pointer::Event::Enter {
            serial: 1,
            surface: surface.clone(),
            surface_x: 11.0,
            surface_y: 3.0,
        };
        let leave = wl_pointer::Event::Leave {
            serial: 9,
            surface: surface.clone(),
        };
        [enter, leave]
    }

    fn vertical_axis() -> wl_pointer::Event {
        wl_pointer::Event::Axis {
            time: 0,
            axis: WEnum::Value(Axis::VerticalScroll),
            value: 2.5,
        }
    }

    /// A scroll turned by `source`, the end of its frame and a scroll of a frame with no source.
    fn framed_scrolls(source: AxisSource) -> [wl_pointer::Event; 4] {
        let axis_source = WEnum::Value(source);
        [
            wl_pointer::Event::AxisSource { axis_source },
            vertical_axis(),
            wl_pointer::Event::Frame,
            vertical_axis(),
        ]
    }

    /// The source of `event` when it is a scroll.
    fn scroll_source_of(event: &Event) -> Option<ScrollSource> {
        match event.2 {
            InteractionEvent::Pointer(PointerEvent::Scroll { source, .. }) => Some(source),
            _ => None,
        }
    }

    /// Enter on `surface` at (11, 3), motion to (12, 3), a left click with
    /// serials 7 and 8, a vertical scroll, a frame and the leave.
    fn pointer_session(surface: &WlSurface) -> Vec<wl_pointer::Event> {
        let [enter, leave] = crossing(surface);
        let motion = wl_pointer::Event::Motion {
            time: 0,
            surface_x: 12.0,
            surface_y: 3.0,
        };
        let axis = vertical_axis();
        let (pressed, released) = (left_button(7, PRESSED), left_button(8, RELEASED));
        vec![
            enter,
            motion,
            pressed,
            released,
            axis,
            wl_pointer::Event::Frame,
            leave,
        ]
    }

    #[test]
    fn pointer_events_reach_the_module_under_the_pointer() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let mut rx = state.hub.pointer_router().tap();
        for event in pointer_session(&surface) {
            deliver(&fake, &mut state, event);
        }

        let mut expected = vec![
            child(enter(SurfaceKind::Bar, 1, 1)),
            child(motion(SurfaceKind::Bar, 1, 1)),
            child(motion(SurfaceKind::Bar, 2, 1)),
        ];
        expected.extend(clicks(SurfaceKind::Bar, 2, 1).map(child));
        expected.push(child(PointerEvent::Scroll {
            surface: SurfaceKind::Bar,
            axis: ScrollAxis::Vertical,
            amount: ScrollDelta::new(2.5),
            source: cranky_events::core::ScrollSource::Wheel,
        }));
        expected.push(child(leave(SurfaceKind::Bar)));
        assert_eq!(drain(&mut rx), expected);
        assert_eq!(state.last_button_serial, Some(PointerSerial::new(8)));
        assert!(state.pointer_surface.is_none());
    }

    /// The source holds for the scrolls of its pointer frame, and the next frame is a wheel's
    /// until it says otherwise.
    #[test]
    fn a_scroll_carries_the_source_of_its_frame() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        let [enter, _] = crossing(&surface);
        deliver(&fake, &mut state, enter);
        let mut rx = state.hub.pointer_router().tap();
        let turned = [
            AxisSource::Finger,
            AxisSource::Continuous,
            AxisSource::WheelTilt,
        ];
        for event in turned.into_iter().flat_map(framed_scrolls) {
            deliver(&fake, &mut state, event);
        }

        let sources: Vec<ScrollSource> =
            drain(&mut rx).iter().filter_map(scroll_source_of).collect();
        let (finger, wheel) = (ScrollSource::Finger, ScrollSource::Wheel);
        assert_eq!(sources, [finger, wheel, finger, wheel, wheel, wheel]);
    }
}

#[cfg(test)]
mod dispatch_keyboard_tests {
    use super::*;
    use crate::adapters::wayland::keyboard::KeyboardInput;
    use crate::adapters::wayland::tests::fixture::pointer::{
        CHILD, Event, OWNER, bar_module, drain, popup,
    };
    use crate::adapters::wayland::tests::fixture::{Fake, popup_kind, solid};
    use cranky_events::core::{InteractionEvent, SurfaceLifecycleEvent};
    use cranky_primitives::{ModuleId, MonitorId, Size};
    use cranky_render::layout_engine::domain::PopupTarget;

    const ESC: u32 = 1;
    const OTHER: u32 = 30;

    fn dismissed(module: u32) -> Event {
        let event = InteractionEvent::Lifecycle(SurfaceLifecycleEvent::PopupDismissed);
        (ModuleId::new(module), MonitorId::new("DP-1"), event)
    }

    fn nested_kind() -> FloatingKind {
        FloatingKind::Popup(PopupTarget::new(
            ModuleId::new(CHILD),
            MonitorId::new("DP-1"),
        ))
    }

    /// `popup_kind()` open with a popup nested inside it; keyboard focus on
    /// the outer one.
    fn nested(fake: &Fake) -> WaylandState {
        let (mut state, outer) = popup(fake, 1);
        let mut inner = fake.floating(Size::new(1, 1), solid(1, 1, [0; 4]));
        inner.parent = Some(popup_kind());
        state.floating_surfaces.insert(nested_kind(), inner);
        state.keyboard = KeyboardInput::with_escape_code(ESC);
        state.keyboard.set_focus(outer);
        state
    }

    fn open(state: &WaylandState) -> Vec<FloatingKind> {
        let mut kinds: Vec<_> = state.floating_surfaces.keys().cloned().collect();
        kinds.sort_by_key(|kind| format!("{kind:?}"));
        kinds
    }

    #[test]
    fn esc_closes_the_focused_popup_and_tells_its_owner() {
        let fake = Fake::new();
        let (mut state, surface) = popup(&fake, 1);
        state.keyboard = KeyboardInput::with_escape_code(ESC);
        state.keyboard.set_focus(surface);
        let mut rx = state.hub.pointer_router().tap();
        assert!(handle_key(&mut state, ESC));
        assert!(state.floating_surfaces.is_empty());
        assert_eq!(drain(&mut rx), vec![dismissed(OWNER)]);
    }

    #[test]
    fn esc_closes_nested_popups_with_their_parent_and_notifies_both() {
        let fake = Fake::new();
        let mut state = nested(&fake);
        let mut rx = state.hub.pointer_router().tap();
        assert!(handle_key(&mut state, ESC));
        assert!(state.floating_surfaces.is_empty());
        assert_eq!(drain(&mut rx), vec![dismissed(CHILD), dismissed(OWNER)]);
    }

    #[test]
    fn esc_on_a_focused_nested_popup_leaves_its_parent_open() {
        let fake = Fake::new();
        let mut state = nested(&fake);
        let inner = state.floating_surfaces[&nested_kind()].surface.clone();
        state.keyboard.set_focus(inner);
        assert!(handle_key(&mut state, ESC));
        assert_eq!(open(&state), vec![popup_kind()]);
    }

    #[test]
    fn other_keys_close_nothing() {
        let fake = Fake::new();
        let mut state = nested(&fake);
        assert!(!handle_key(&mut state, OTHER));
        assert_eq!(state.floating_surfaces.len(), 2);
    }

    #[test]
    fn esc_without_keyboard_focus_closes_nothing() {
        let fake = Fake::new();
        let mut state = nested(&fake);
        let focus = state.keyboard.focus().cloned().unwrap();
        state.keyboard.forget_focus(&focus);
        assert!(!handle_key(&mut state, ESC));
        assert_eq!(state.floating_surfaces.len(), 2);
    }

    #[test]
    fn esc_with_focus_on_the_bar_closes_nothing() {
        let fake = Fake::new();
        let mut state = nested(&fake);
        let bar = bar_module(&fake, &mut state);
        state.keyboard.set_focus(bar);
        assert!(!handle_key(&mut state, ESC));
        assert_eq!(state.floating_surfaces.len(), 2);
    }

    #[test]
    fn esc_with_focus_on_a_panel_leaves_the_panel_open() {
        let fake = Fake::new();
        let mut state = nested(&fake);
        let panel =
            FloatingKind::Panel(PopupTarget::new(ModuleId::new(77), MonitorId::new("DP-1")));
        let floating = fake.floating(Size::new(1, 1), solid(1, 1, [0; 4]));
        let surface = floating.surface.clone();
        state.floating_surfaces.insert(panel.clone(), floating);
        state.keyboard.set_focus(surface);
        // The panel's bar closes the popups it has open; the panel is not one of them.
        assert!(handle_key(&mut state, ESC));
        assert_eq!(open(&state), vec![panel]);
    }

    #[test]
    fn tearing_down_the_focused_popup_drops_the_focus() {
        let fake = Fake::new();
        let mut state = nested(&fake);
        teardown_floating(&mut state, &popup_kind(), TeardownCause::External);
        assert!(state.keyboard.focus().is_none());
    }

    /// A `Leave` for the surface focus already moved away from (a grab
    /// chain changing hands) must not wipe the newer focus.
    #[test]
    fn forgetting_a_surface_keeps_focus_that_moved_elsewhere() {
        let fake = Fake::new();
        let mut state = nested(&fake);
        let outer = state.keyboard.focus().cloned().unwrap();
        let inner = state.floating_surfaces[&nested_kind()].surface.clone();
        state.keyboard.set_focus(inner.clone());
        state.keyboard.forget_focus(&outer);
        assert_eq!(state.keyboard.focus(), Some(&inner));
        state.keyboard.forget_focus(&inner);
        assert!(state.keyboard.focus().is_none());
    }
}
