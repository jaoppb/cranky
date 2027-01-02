//! The pointer cursor over the bar's surfaces, set through cursor-shape-v1.
//!
//! The compositor leaves the cursor undefined on `wl_pointer.enter`, so every enter sets the
//! default arrow with its serial, and the modules then ask for other shapes as the pointer moves.
//! A request is sent only when the shape changes. Without the protocol the cursor is never
//! touched, `none` included: core `wl_pointer` could hide it but not bring it back.
use super::dispatch_pointer::handle_pointer_enter;
use super::state::WaylandState;
use cranky_events::core::ScrollSource;
use cranky_primitives::cursor::CursorShape;
use cranky_render::layout_engine::domain::CursorRequest;
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Proxy, QueueHandle, delegate_noop};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1;
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

/// Every shape with its name in the protocol; the hidden pointer has none.
const SHAPES: [(CursorShape, Shape); 34] = [
    (CursorShape::Default, Shape::Default),
    (CursorShape::ContextMenu, Shape::ContextMenu),
    (CursorShape::Help, Shape::Help),
    (CursorShape::Pointer, Shape::Pointer),
    (CursorShape::Progress, Shape::Progress),
    (CursorShape::Wait, Shape::Wait),
    (CursorShape::Cell, Shape::Cell),
    (CursorShape::Crosshair, Shape::Crosshair),
    (CursorShape::Text, Shape::Text),
    (CursorShape::VerticalText, Shape::VerticalText),
    (CursorShape::Alias, Shape::Alias),
    (CursorShape::Copy, Shape::Copy),
    (CursorShape::Move, Shape::Move),
    (CursorShape::NoDrop, Shape::NoDrop),
    (CursorShape::NotAllowed, Shape::NotAllowed),
    (CursorShape::Grab, Shape::Grab),
    (CursorShape::Grabbing, Shape::Grabbing),
    (CursorShape::EResize, Shape::EResize),
    (CursorShape::NResize, Shape::NResize),
    (CursorShape::NeResize, Shape::NeResize),
    (CursorShape::NwResize, Shape::NwResize),
    (CursorShape::SResize, Shape::SResize),
    (CursorShape::SeResize, Shape::SeResize),
    (CursorShape::SwResize, Shape::SwResize),
    (CursorShape::WResize, Shape::WResize),
    (CursorShape::EwResize, Shape::EwResize),
    (CursorShape::NsResize, Shape::NsResize),
    (CursorShape::NeswResize, Shape::NeswResize),
    (CursorShape::NwseResize, Shape::NwseResize),
    (CursorShape::ColResize, Shape::ColResize),
    (CursorShape::RowResize, Shape::RowResize),
    (CursorShape::AllScroll, Shape::AllScroll),
    (CursorShape::ZoomIn, Shape::ZoomIn),
    (CursorShape::ZoomOut, Shape::ZoomOut),
];

/// The protocol's name for `shape`; none for the hidden pointer.
fn protocol_shape(shape: CursorShape) -> Option<Shape> {
    SHAPES
        .iter()
        .find(|(ours, _)| *ours == shape)
        .map(|(_, wire)| *wire)
}

delegate_noop!(WaylandState: WpCursorShapeManagerV1);
delegate_noop!(WaylandState: WpCursorShapeDeviceV1);

/// The seat's pointer, the globals a click or a hover uses and what the pointer shows now.
#[derive(Debug, Default)]
pub struct PointerDevice {
    /// The seat's pointer, once it has one.
    pub(super) proxy: Option<WlPointer>,
    /// Turns a click into a token another app raises its window with, where it is offered.
    pub(super) activation: Option<XdgActivationV1>,
    /// The manager, with the queue its device is created on.
    manager: Option<(WpCursorShapeManagerV1, QueueHandle<WaylandState>)>,
    device: Option<WpCursorShapeDeviceV1>,
    /// The serial of the enter the pointer is under; none while it is over no surface of ours.
    serial: Option<u32>,
    shown: Option<CursorShape>,
    reported: MissingProtocol,
    /// What turns the scroll of the frame in progress.
    pub(super) scroll_source: ScrollSource,
}

/// Whether the missing protocol was logged.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum MissingProtocol {
    #[default]
    Unreported,
    Reported,
}

impl PointerDevice {
    pub(super) fn bind(
        &mut self,
        manager: WpCursorShapeManagerV1,
        queue_handle: QueueHandle<WaylandState>,
    ) {
        self.manager = Some((manager, queue_handle));
    }

    /// Lets go of the seat's pointer and of the cursor-shape device made from it; the manager is
    /// kept for the next one.
    pub(super) fn release(&mut self) {
        if let Some(device) = self.device.take() {
            device.destroy();
        }
        if let Some(pointer) = self.proxy.take()
            && pointer.version() >= 3
        {
            pointer.release();
        }
    }
}

/// The pointer entered `surface` at `position` with `serial`: shows the default arrow, which the
/// compositor leaves undefined, and routes the enter.
pub(super) fn entered_with(
    state: &mut WaylandState,
    serial: u32,
    (surface, position): (&WlSurface, (f64, f64)),
) {
    state.pointer.serial = Some(serial);
    state.pointer.shown = None;
    show(state, CursorShape::Default);
    handle_pointer_enter(state, surface, position);
}

/// The pointer left our surfaces, so their cursor is no longer ours to set.
pub(super) const fn cursor_left(state: &mut WaylandState) {
    state.pointer.serial = None;
    state.pointer.shown = None;
}

/// Shows what `request` asks for, unless the pointer has moved off the surface it names.
pub(super) fn request_cursor(state: &mut WaylandState, request: &CursorRequest) {
    if state.pointer_target.as_ref() == Some(request.target()) {
        show(state, request.shape());
    }
}

fn show(state: &mut WaylandState, shape: CursorShape) {
    let (Some(serial), Some(pointer)) = (state.pointer.serial, state.pointer.proxy.as_ref()) else {
        return;
    };
    if state.pointer.shown == Some(shape) {
        return;
    }
    let Some((manager, queue_handle)) = state.pointer.manager.as_ref() else {
        report_missing(&mut state.pointer.reported);
        return;
    };
    match protocol_shape(shape) {
        Some(wire) => {
            let device = state
                .pointer
                .device
                .get_or_insert_with(|| manager.get_pointer(pointer, queue_handle, ()));
            device.set_shape(serial, wire);
        }
        None => pointer.set_cursor(serial, None, 0, 0),
    }
    state.pointer.shown = Some(shape);
}

fn report_missing(reported: &mut MissingProtocol) {
    if *reported == MissingProtocol::Unreported {
        *reported = MissingProtocol::Reported;
        log_no_cursor_shape();
    }
}

/// Logs that the compositor has no cursor-shape-v1, so the cursor is left alone.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_no_cursor_shape() {
    tracing::debug!("wp_cursor_shape_manager_v1 is not available; leaving the cursor alone");
}
