//! The pointer over a bar painted into one buffer: the module under it is found in the layers,
//! events carry module-local positions, and a held button keeps its target.

use super::composite_bar::{BASE, GREEN, handle, module, root, with_composite_bar};
use crate::adapters::wayland::dispatch_pointer::{
    handle_pointer_axis, handle_pointer_button, handle_pointer_enter, handle_pointer_motion,
    record_button_serial, route,
};
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::tests::fixture::Fake;
use crate::adapters::wayland::tests::fixture::pointer::{
    Event, LEFT, PRESSED, RELEASED, drain, enter, leave, motion, press, release,
};
use cranky_events::core::{InteractionEvent, PointerEvent, ScrollAxis, ScrollDelta, SurfaceKind};
use cranky_primitives::geometry::Position;
use cranky_primitives::{ModuleId, MonitorId};
use wayland_client::WEnum;
use wayland_client::protocol::wl_pointer::Axis;

const ROOT: u32 = 1;
const MODULE: u32 = 2;

/// A composite bar of an 8×2 root with module 2 over x 2..4.
fn with_module(fake: &Fake) -> WaylandState {
    let mut state = with_composite_bar(fake);
    handle(fake, &mut state, &root(BASE));
    handle(fake, &mut state, &module(2, GREEN));
    state
}

fn routed(module: u32, event: PointerEvent) -> Event {
    (
        ModuleId::new(module),
        MonitorId::new("DP-1"),
        InteractionEvent::Pointer(event),
    )
}

fn target_of(state: &WaylandState, x: i32) -> Option<(u32, Position)> {
    let surface = state.bars[0].surface.clone();
    route(state, &surface, Position::new(x, 0)).map(|((id, _, _), local)| (id.value(), local))
}

#[test]
fn a_position_in_a_composited_module_routes_to_it_in_module_coordinates() {
    let fake = Fake::new();
    let state = with_module(&fake);

    assert_eq!(target_of(&state, 3), Some((MODULE, Position::new(1, 0))));
    assert_eq!(target_of(&state, 0), Some((ROOT, Position::new(0, 0))));
    assert_eq!(target_of(&state, 4), Some((ROOT, Position::new(4, 0))));
}

#[test]
fn crossing_into_a_module_and_out_sends_leave_and_enter() {
    let fake = Fake::new();
    let mut state = with_module(&fake);
    let mut rx = state.hub.pointer_router().tap();
    let surface = state.bars[0].surface.clone();

    handle_pointer_enter(&mut state, &surface, (0.0, 0.0));
    handle_pointer_motion(&mut state, (3.0, 0.0));
    handle_pointer_motion(&mut state, (6.0, 0.0));

    let bar = SurfaceKind::Bar;
    assert_eq!(
        drain(&mut rx),
        vec![
            routed(ROOT, enter(bar, 0, 0)),
            routed(ROOT, leave(bar)),
            routed(MODULE, enter(bar, 1, 0)),
            routed(MODULE, motion(bar, 1, 0)),
            routed(MODULE, leave(bar)),
            routed(ROOT, enter(bar, 6, 0)),
            routed(ROOT, motion(bar, 6, 0)),
        ]
    );
}

#[test]
fn a_press_on_a_module_keeps_its_target_while_the_button_is_held() {
    let fake = Fake::new();
    let mut state = with_module(&fake);
    let mut rx = state.hub.pointer_router().tap();
    let surface = state.bars[0].surface.clone();
    handle_pointer_enter(&mut state, &surface, (3.0, 0.0));
    drain(&mut rx);

    record_button_serial(&mut state, 7);
    handle_pointer_button(&mut state, LEFT, PRESSED);
    handle_pointer_motion(&mut state, (6.0, 0.0));
    record_button_serial(&mut state, 8);
    handle_pointer_button(&mut state, LEFT, RELEASED);

    let bar = SurfaceKind::Bar;
    let mut expected = vec![
        routed(MODULE, press(bar, 1, 0)),
        routed(MODULE, motion(bar, 4, 0)),
    ];
    expected.extend(release(bar, 4, 0).map(|event| routed(MODULE, event)));
    expected.extend([routed(MODULE, leave(bar)), routed(ROOT, enter(bar, 6, 0))]);
    assert_eq!(drain(&mut rx), expected);
}

#[test]
fn a_scroll_over_a_composited_module_reaches_it() {
    let fake = Fake::new();
    let mut state = with_module(&fake);
    let mut rx = state.hub.pointer_router().tap();
    let surface = state.bars[0].surface.clone();
    handle_pointer_enter(&mut state, &surface, (3.0, 0.0));
    drain(&mut rx);

    handle_pointer_axis(&mut state, WEnum::Value(Axis::VerticalScroll), 2.5);

    let scroll = PointerEvent::Scroll {
        surface: SurfaceKind::Bar,
        axis: ScrollAxis::Vertical,
        amount: ScrollDelta::new(2.5),
        source: cranky_events::core::ScrollSource::Wheel,
    };
    assert_eq!(drain(&mut rx), vec![routed(MODULE, scroll)]);
}
