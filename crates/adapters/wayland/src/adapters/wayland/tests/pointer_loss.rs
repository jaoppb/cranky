//! A seat that loses its pointer: nothing the pointer was doing outlives it, its objects are let
//! go of, and the next pointer is asked for.
use super::fixture::pointer::{
    CHILD, LEFT, PRESSED, bar, bar_module, child, drain, enter as entered, leave, motion, popup,
    press,
};
use super::fixture::{Fake, wire};
use crate::adapters::wayland::cursor::request_cursor;
use crate::adapters::wayland::dispatch_pointer::{handle_pointer_button, handle_pointer_motion};
use crate::adapters::wayland::state::WaylandState;
use cranky_config::domain::Paint;
use cranky_events::core::SurfaceKind;
use cranky_events::signals::BarSite;
use cranky_primitives::cursor::CursorShape;
use cranky_primitives::{BarName, ModuleId, MonitorId};
use cranky_render::layout_engine::domain::CursorRequest;
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_seat::{Capability, WlSeat};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Dispatch, Proxy};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1;

/// `wl_seat.get_pointer`.
const GET_SEAT_POINTER: u16 = 0;
/// `wl_pointer.release`.
const RELEASE_POINTER: u16 = 1;
/// `wp_cursor_shape_manager_v1.get_pointer`.
const GET_SHAPE_DEVICE: u16 = 1;
/// `wp_cursor_shape_device_v1.destroy`.
const DESTROY_SHAPE_DEVICE: u16 = 0;

/// The popup of the pointer fixture, on a seat with a pointer and the cursor-shape protocol.
fn hovering(fake: &Fake) -> (WaylandState, WlSurface) {
    let (mut state, surface) = popup(fake, 1);
    let manager: WpCursorShapeManagerV1 = fake.global(8, 1);
    state.pointer.bind(manager, fake.queue_handle.clone());
    state.seat = Some(fake.seat());
    fake.seat_capabilities(&mut state, Capability::Pointer);
    enter(fake, &mut state, &surface);
    (state, surface)
}

/// Delivers an enter on the composited child through the real `wl_pointer` handler.
fn enter(fake: &Fake, state: &mut WaylandState, surface: &WlSurface) {
    let pointer = state.pointer.proxy.clone().expect("a pointer");
    let event = wl_pointer::Event::Enter {
        serial: 1,
        surface: surface.clone(),
        surface_x: 11.0,
        surface_y: 3.0,
    };
    <WaylandState as Dispatch<WlPointer, ()>>::event(
        state,
        &pointer,
        event,
        &(),
        fake.connection(),
        &fake.queue_handle,
    );
}

fn ask_for_the_hand(state: &mut WaylandState) {
    let target = (
        ModuleId::new(CHILD),
        MonitorId::new("DP-1"),
        SurfaceKind::Bar,
    );
    request_cursor(state, &CursorRequest::new(target, CursorShape::Pointer));
}

#[test]
fn a_lost_pointer_is_released_with_its_cursor_shape_device() {
    let fake = Fake::new();
    let (mut state, _surface) = hovering(&fake);
    let pointer = state.pointer.proxy.clone().expect("a pointer");
    let device = fake
        .requests()
        .into_iter()
        .find(|request| request.opcode == GET_SHAPE_DEVICE && request.args[1] == wire::id(&pointer))
        .map(|request| request.arg)
        .expect("a cursor-shape device");

    fake.seat_capabilities(&mut state, Capability::empty());

    let sent: Vec<_> = fake
        .requests()
        .into_iter()
        .map(|request| (request.object, request.opcode))
        .collect();
    assert_eq!(
        sent,
        [
            (device, DESTROY_SHAPE_DEVICE),
            (pointer.id().protocol_id(), RELEASE_POINTER)
        ]
    );
    assert!(state.pointer.proxy.is_none());
}

#[test]
fn a_returning_pointer_is_asked_for_and_gets_a_cursor_shape_device_of_its_own() {
    let fake = Fake::new();
    let (mut state, surface) = hovering(&fake);
    let seat = wire::id(state.seat.as_ref().expect("a seat"));
    fake.seat_capabilities(&mut state, Capability::empty());
    fake.requests();

    fake.seat_capabilities(&mut state, Capability::Pointer);
    let asked = fake.requests();
    enter(&fake, &mut state, &surface);

    let pointer = state.pointer.proxy.clone().expect("a new pointer");
    assert_eq!(
        asked
            .iter()
            .map(|request| (request.object, request.opcode, request.arg))
            .collect::<Vec<_>>(),
        [(seat, GET_SEAT_POINTER, wire::id(&pointer))]
    );
    assert!(fake.requests().iter().any(|request| {
        request.opcode == GET_SHAPE_DEVICE && request.args[1] == wire::id(&pointer)
    }));
}

/// A tooltip and a hover style end on the module's `PointerLeave`.
#[test]
fn a_pointer_that_never_returns_leaves_what_it_hovered_once() {
    let fake = Fake::new();
    let (mut state, _surface) = hovering(&fake);
    let mut rx = state.hub.pointer_router().tap();

    fake.seat_capabilities(&mut state, Capability::empty());
    fake.seat_capabilities(&mut state, Capability::empty());

    assert_eq!(drain(&mut rx), [child(leave(SurfaceKind::Bar))]);
    assert_eq!(state.pointer_target, None);
    assert!(state.pointer_surface.is_none());
    fake.requests();
    ask_for_the_hand(&mut state);
    assert_eq!(fake.requests(), []);
}

#[test]
fn a_pointer_lost_with_a_button_held_clicks_nothing() {
    let fake = Fake::new();
    let (mut state, _surface) = hovering(&fake);
    let mut rx = state.hub.pointer_router().tap();
    handle_pointer_button(&mut state, LEFT, PRESSED);
    let site = BarSite::new(
        BarName::new("drawer").expect("a name"),
        MonitorId::new("DP-1"),
    );
    state.pointer_grab.note_dismissals(vec![site]);

    fake.seat_capabilities(&mut state, Capability::empty());

    assert_eq!(
        drain(&mut rx),
        [
            child(press(SurfaceKind::Bar, 1, 1)),
            child(leave(SurfaceKind::Bar))
        ]
    );
    assert_eq!(state.pointer_grab.take_dismissals().len(), 0);
}

#[test]
fn the_pointer_after_one_lost_with_a_button_held_is_not_held_by_it() {
    let fake = Fake::new();
    let (mut state, _surface) = hovering(&fake);
    handle_pointer_button(&mut state, LEFT, PRESSED);
    fake.seat_capabilities(&mut state, Capability::empty());
    let mut rx = state.hub.pointer_router().tap();

    let other = bar_module(&fake, &mut state);
    state.pointer_surface = Some(other);
    handle_pointer_motion(&mut state, (2.0, 2.0));

    assert_eq!(
        drain(&mut rx),
        [
            bar(entered(SurfaceKind::Bar, 2, 2)),
            bar(motion(SurfaceKind::Bar, 2, 2))
        ]
    );
}

/// `wl_pointer.release` only exists from version 3.
#[test]
fn a_pointer_before_version_3_is_forgotten_without_release() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Composite);
    let registry = fake
        .connection()
        .display()
        .get_registry(&fake.queue_handle, ());
    let seat: WlSeat = registry.bind(6, 2, &fake.queue_handle, ());
    state.seat = Some(seat);
    fake.seat_capabilities(&mut state, Capability::Pointer);
    fake.requests();

    fake.seat_capabilities(&mut state, Capability::empty());

    assert!(state.pointer.proxy.is_none());
    assert_eq!(fake.requests(), []);
}
