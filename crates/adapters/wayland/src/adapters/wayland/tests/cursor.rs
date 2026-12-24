//! What reaches the compositor for the pointer cursor: the default on enter, the shapes the
//! module under the pointer asks for, each once, and nothing without the protocol.
use super::fixture::Fake;
use super::fixture::wire::{self, Request};
use crate::adapters::wayland::cursor::request_cursor;
use crate::adapters::wayland::state::WaylandState;
use cranky_config::domain::Paint;
use cranky_events::core::SurfaceKind;
use cranky_primitives::cursor::CursorShape;
use cranky_primitives::{ModuleId, MonitorId};
use cranky_render::layout_engine::domain::CursorRequest;
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Dispatch, Proxy};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1;

/// `wp_cursor_shape_manager_v1.get_pointer`.
const GET_POINTER: u16 = 1;
/// `wp_cursor_shape_device_v1.set_shape`.
const SET_SHAPE: u16 = 1;
/// `wl_pointer.set_cursor`.
const SET_CURSOR: u16 = 0;

/// Whether the compositor announces cursor-shape-v1.
#[derive(Clone, Copy)]
enum Protocol {
    Announced,
    Missing,
}

struct Rig {
    fake: Fake,
    state: WaylandState,
    pointer: WlPointer,
    surface: WlSurface,
    manager: Option<u32>,
}

fn target(module: u32) -> (ModuleId, MonitorId, SurfaceKind) {
    (
        ModuleId::new(module),
        MonitorId::new("DP-1"),
        SurfaceKind::Bar,
    )
}

impl Rig {
    /// A pointer and a surface of module 3.
    fn new(protocol: Protocol) -> Self {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let pointer = fake.seat().get_pointer(&fake.queue_handle, ());
        state.pointer.proxy = Some(pointer.clone());
        let manager = matches!(protocol, Protocol::Announced).then(|| {
            let manager: WpCursorShapeManagerV1 = fake.global(8, 1);
            state
                .pointer
                .bind(manager.clone(), fake.queue_handle.clone());
            wire::id(&manager)
        });
        let surface = fake.surface();
        state.surface_to_id.insert(surface.clone(), target(3));
        fake.requests();
        Self {
            fake,
            state,
            pointer,
            surface,
            manager,
        }
    }

    fn deliver(&mut self, event: wl_pointer::Event) {
        <WaylandState as Dispatch<WlPointer, ()>>::event(
            &mut self.state,
            &self.pointer,
            event,
            &(),
            self.fake.connection(),
            &self.fake.queue_handle,
        );
    }

    fn enter(&mut self, serial: u32) {
        let surface = self.surface.clone();
        self.deliver(wl_pointer::Event::Enter {
            serial,
            surface,
            surface_x: 1.0,
            surface_y: 1.0,
        });
    }

    fn ask(&mut self, module: u32, shape: CursorShape) {
        request_cursor(&mut self.state, &CursorRequest::new(target(module), shape));
    }

    /// The `(serial, shape)` of every `set_shape` sent since the last call.
    fn shapes(&self) -> Vec<(u32, u32)> {
        let requests = self.fake.requests();
        let device = requests
            .iter()
            .find(|request| Some(request.object) == self.manager && request.opcode == GET_POINTER)
            .map(|request| request.arg);
        requests
            .iter()
            .filter(|request| Some(request.object) == device && request.opcode == SET_SHAPE)
            .map(|request| (request.args[0], request.args[1]))
            .collect()
    }

    fn sent_to_pointer(&self, requests: &[Request]) -> Vec<[u32; 2]> {
        requests
            .iter()
            .filter(|request| {
                request.object == self.pointer.id().protocol_id() && request.opcode == SET_CURSOR
            })
            .map(|request| [request.args[0], request.args[1]])
            .collect()
    }
}

fn shape(wire: Shape) -> u32 {
    wire.into()
}

#[test]
fn an_enter_sets_the_default_and_a_request_sets_its_shape_once() {
    let mut rig = Rig::new(Protocol::Announced);

    rig.enter(5);
    rig.ask(3, CursorShape::Default);
    rig.ask(3, CursorShape::Pointer);
    rig.ask(3, CursorShape::Pointer);

    assert_eq!(
        rig.shapes(),
        [(5, shape(Shape::Default)), (5, shape(Shape::Pointer))]
    );
}

#[test]
fn a_request_for_a_surface_the_pointer_is_not_on_sends_nothing() {
    let mut rig = Rig::new(Protocol::Announced);
    rig.enter(5);
    rig.shapes();

    rig.ask(4, CursorShape::Pointer);
    let surface = rig.surface.clone();
    rig.deliver(wl_pointer::Event::Leave { serial: 6, surface });
    rig.ask(3, CursorShape::Pointer);

    assert_eq!(rig.fake.requests(), []);
}

#[test]
fn hiding_the_pointer_sets_no_cursor_surface_and_a_shape_brings_it_back() {
    let mut rig = Rig::new(Protocol::Announced);
    rig.enter(5);
    rig.fake.requests();

    rig.ask(3, CursorShape::Hidden);
    let hidden = rig.fake.requests();
    rig.ask(3, CursorShape::Grabbing);

    assert_eq!(rig.sent_to_pointer(&hidden), [[5, 0]]);
    assert_eq!(rig.fake.requests().len(), 1);
}

#[test]
fn without_the_protocol_the_cursor_is_left_alone() {
    let mut rig = Rig::new(Protocol::Missing);

    rig.enter(5);
    rig.ask(3, CursorShape::Hidden);
    rig.ask(3, CursorShape::Pointer);

    assert_eq!(rig.fake.requests(), []);
}
