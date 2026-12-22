//! The modules the read model stopped listing are pruned from a bar, in both forms, and an open
//! popup changes how it holds its children in place.

use super::bar_slide::sent;
use super::composite_bar::{BASE, GREEN, handle, module, root, with_composite_bar};
use crate::adapters::wayland::floating_anchor::ChildPlacement;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::{Conversion, convert_floating};
use crate::adapters::wayland::tests::fixture::wire::id;
use crate::adapters::wayland::tests::fixture::{Fake, committed_bytes, popup_kind, solid};
use cranky_config::domain::Paint;
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
use cranky_primitives::{ModuleId, MonitorId};

/// `wl_subsurface.destroy` and `wl_surface.destroy`.
const DESTROY: u16 = 0;
const MODULE: u32 = 2;

/// The pixels of the root alone.
fn base() -> Vec<u8> {
    [BASE; 16].concat()
}

/// A subsurface bar on DP-1 holding the root and module 2 at x 2.
fn with_subsurface_bar(fake: &Fake) -> WaylandState {
    let mut state = fake.state(Paint::Composite);
    state.bars.push(fake.bar("DP-1", 1));
    handle(fake, &mut state, &root(BASE));
    handle(fake, &mut state, &module(2, GREEN));
    state
}

/// A render pass' prune of `state`, the read model listing the modules `listed`.
fn prune(state: &mut WaylandState, listed: &[u32]) {
    let listed: Vec<ModuleId> = listed.iter().copied().map(ModuleId::new).collect();
    state.prune_stale_children(&listed);
}

/// Changes the popup `kind` to hold its children as `embed`.
fn convert(fake: &Fake, state: &mut WaylandState, embed: Paint) {
    let conversion = Conversion::new(embed, &fake.queue_handle);
    convert_floating(state, &popup_kind(), &conversion);
}

#[test]
fn a_module_the_read_model_no_longer_lists_loses_its_layer_and_the_pixels_return_to_the_base() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    handle(&fake, &mut state, &root(BASE));
    handle(&fake, &mut state, &module(2, GREEN));
    handle(&fake, &mut state, &module(4, [9, 0, 0, 255]));
    fake.requests();

    prune(&mut state, &[1]);

    let damage = crate::adapters::wayland::tests::fixture::wire::damage_of(
        &fake.requests(),
        &state.bars[0].surface,
    );
    assert_eq!(damage.len(), 1, "one commit for both");
    assert_eq!(
        committed_bytes(&mut state.bars[0].shm_buffer),
        base(),
        "back to the base"
    );
    assert!(
        state.bars[0]
            .canvas
            .children
            .layers()
            .expect("layers")
            .is_empty()
    );
}

#[test]
fn a_listed_module_keeps_its_layer() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    handle(&fake, &mut state, &root(BASE));
    handle(&fake, &mut state, &module(2, GREEN));

    prune(&mut state, &[1, MODULE]);

    assert!(
        state.bars[0]
            .canvas
            .children
            .layers()
            .expect("layers")
            .get(ModuleId::new(MODULE))
            .is_some()
    );
}

#[test]
fn a_module_the_read_model_no_longer_lists_loses_its_subsurface_and_its_route() {
    let fake = Fake::new();
    let mut state = with_subsurface_bar(&fake);
    let child = state.bars[0].canvas.children.surfaces_map()[&ModuleId::new(MODULE)]
        .surface
        .clone();
    let child_id = id(&child);
    fake.requests();

    prune(&mut state, &[1]);

    assert_eq!(sent(&fake.requests(), child_id, DESTROY).len(), 1);
    assert!(state.bars[0].canvas.children.surfaces_map().is_empty());
    assert!(!state.surface_to_id.contains_key(&child));
}

#[test]
fn a_pruned_pointer_target_gets_no_further_event() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    handle(&fake, &mut state, &root(BASE));
    handle(&fake, &mut state, &module(2, GREEN));
    let mut rx = state.hub.pointer_router().tap();
    let surface = state.bars[0].surface.clone();
    crate::adapters::wayland::dispatch_pointer::handle_pointer_enter(
        &mut state,
        &surface,
        (3.0, 0.0),
    );
    while rx.try_recv().is_ok() {}

    prune(&mut state, &[1]);
    crate::adapters::wayland::dispatch_pointer::handle_pointer_leave(&mut state);

    assert!(rx.try_recv().is_err(), "no leave for a module that is gone");
}

/// An open 20×10 popup owned by module 1 with module 9 as a child at (10, 2), in `embed`.
fn popup_holding(fake: &Fake, embed: Paint) -> WaylandState {
    let mut state = fake.state(embed);
    state.bars.push(fake.bar("DP-1", 1));
    let mut floating = fake.floating_with((Size::new(20, 10), solid(20, 10, [0; 4])), embed);
    floating.configure.mark_configured();
    let frame = ModuleFrame::new(
        ModuleId::new(9),
        MonitorId::new("DP-1"),
        PlacedBuffer::new(Position::new(10, 2), solid(4, 4, [1; 4])),
    );
    floating.children.remember(frame);
    state.floating_surfaces.insert(popup_kind(), floating);
    state
}

#[test]
fn an_open_popup_converts_both_ways_and_still_answers_where_its_child_is() {
    let fake = Fake::new();
    let mut state = popup_holding(&fake, Paint::Composite);
    let kind = popup_kind();
    let placement = |state: &WaylandState| {
        state.floating_surfaces[&kind]
            .children
            .placement(ModuleId::new(9))
    };
    let expected = Some(ChildPlacement::new(10, 2, Size::new(4, 4)));

    convert(&fake, &mut state, Paint::Subsurface);
    let on_subsurface = placement(&state);
    let routed = state.floating_surfaces[&kind]
        .children
        .surfaces()
        .all(|surface| state.surface_to_id.contains_key(surface));
    convert(&fake, &mut state, Paint::Composite);

    assert_eq!(on_subsurface, expected);
    assert!(routed);
    assert_eq!(placement(&state), expected);
    assert!(state.floating_surfaces[&kind].children.layers().is_some());
    assert!(
        state.surface_to_id.is_empty(),
        "no route of a destroyed subsurface"
    );
}
