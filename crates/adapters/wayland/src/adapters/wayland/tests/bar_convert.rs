//! A bar changing how it paints its modules, a popup changing how it holds them, and the modules
//! the read model stopped listing: the other form is built from the frames held, in place.

use super::bar_slide::{ATTACH, sent};
use super::composite_bar::{BASE, GREEN, handle, module, root, with_composite_bar};
use crate::adapters::wayland::floating_anchor::ChildPlacement;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::{Conversion, convert_floating};
use crate::adapters::wayland::tests::fixture::wire::id;
use crate::adapters::wayland::tests::fixture::{Fake, committed_bytes, popup_kind, solid};
use crate::domain::AppReadModel;
use cranky_config::domain::{BarConfig, BarsConfig, Config, PopupEmbed};
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
use cranky_primitives::{ModuleId, MonitorId};
use std::collections::BTreeMap;

/// `wl_subsurface.destroy` and `wl_surface.destroy`.
const DESTROY: u16 = 0;
/// `wl_subsurface.set_position`.
const SET_POSITION: u16 = 1;
const MODULE: u32 = 2;

/// A read model whose bar `main` paints as `paint` and that lists the modules `listed`.
fn model(paint: PopupEmbed, listed: &[u32]) -> AppReadModel {
    let bar = BarConfig::default().with_paint(paint);
    let config = Config::default().with_bars(BarsConfig::new(vec![bar]));
    let mut model = AppReadModel::new(config, BTreeMap::new());
    model.set_module_ids(listed.iter().copied().map(ModuleId::new).collect());
    model
}

fn blend(layer_x: Option<usize>) -> Vec<u8> {
    let mut pixels = [BASE; 16];
    for pixel in pixels.iter_mut().skip(layer_x.unwrap_or(16)).take(2) {
        *pixel = GREEN;
    }
    pixels.concat()
}

/// A subsurface bar on DP-1 holding the root and module 2 at x 2.
fn with_subsurface_bar(fake: &Fake) -> WaylandState {
    let mut state = fake.state(PopupEmbed::Composite);
    state.bars.push(fake.bar("DP-1", 1));
    handle(fake, &mut state, &root(BASE));
    handle(fake, &mut state, &module(2, GREEN));
    state
}

fn paint(fake: &Fake, state: &mut WaylandState, model: &AppReadModel) {
    state.paint_bars(&fake.queue_handle, model);
}

/// A render pass of `state` whose config paints as `form`, both modules listed.
fn paint_as(fake: &Fake, state: &mut WaylandState, form: PopupEmbed) {
    paint(fake, state, &model(form, &[1, MODULE]));
}

/// Changes the popup `kind` to hold its children as `embed`.
fn convert(fake: &Fake, state: &mut WaylandState, embed: PopupEmbed) {
    let conversion = Conversion::new(embed, &fake.queue_handle);
    convert_floating(state, &popup_kind(), &conversion);
}

#[test]
fn a_reload_to_subsurface_gives_each_held_frame_a_subsurface_and_the_root_its_own_frame() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    handle(&fake, &mut state, &root(BASE));
    handle(&fake, &mut state, &module(2, GREEN));
    fake.requests();

    paint_as(&fake, &mut state, PopupEmbed::Subsurface);

    let requests = fake.requests();
    let bar = &mut state.bars[0];
    assert_eq!(
        committed_bytes(&mut bar.shm_buffer),
        blend(None),
        "the root's own frame alone"
    );
    let children = bar.canvas.children.surfaces_map();
    let child = &children[&ModuleId::new(MODULE)];
    assert_eq!((child.x, child.y), (2, 0));
    let position = sent(&requests, id(&child.subsurface), SET_POSITION);
    assert_eq!(position.len(), 1);
    let unmapped = sent(&requests, id(&bar.surface), ATTACH)
        .iter()
        .any(|request| request.arg == 0);
    assert!(!unmapped, "the layer surface is never unmapped");
    assert!(state.surface_to_id.contains_key(&child.surface));
}

#[test]
fn a_reload_to_composite_destroys_every_subsurface_and_commits_the_blend() {
    let fake = Fake::new();
    let mut state = with_subsurface_bar(&fake);
    let child = state.bars[0].canvas.children.surfaces_map()[&ModuleId::new(MODULE)]
        .surface
        .clone();
    let (child_id, subsurface) = (
        id(&child),
        id(&state.bars[0].canvas.children.surfaces_map()[&ModuleId::new(MODULE)].subsurface),
    );
    fake.requests();

    paint_as(&fake, &mut state, PopupEmbed::Composite);

    let requests = fake.requests();
    assert_eq!(sent(&requests, subsurface, DESTROY).len(), 1);
    assert_eq!(sent(&requests, child_id, DESTROY).len(), 1);
    assert!(!state.surface_to_id.contains_key(&child));
    assert_eq!(
        committed_bytes(&mut state.bars[0].shm_buffer),
        blend(Some(2))
    );
    assert!(state.bars[0].canvas.children.layers().is_some());
}

#[test]
fn a_bar_already_painted_as_its_config_says_is_left_alone() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    handle(&fake, &mut state, &root(BASE));
    handle(&fake, &mut state, &module(2, GREEN));
    fake.requests();

    paint_as(&fake, &mut state, PopupEmbed::Composite);

    assert_eq!(fake.requests(), Vec::new());
}

#[test]
fn a_module_the_read_model_no_longer_lists_loses_its_layer_and_the_pixels_return_to_the_base() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    handle(&fake, &mut state, &root(BASE));
    handle(&fake, &mut state, &module(2, GREEN));
    handle(&fake, &mut state, &module(4, [9, 0, 0, 255]));
    fake.requests();

    paint(&fake, &mut state, &model(PopupEmbed::Composite, &[1]));

    let damage = crate::adapters::wayland::tests::fixture::wire::damage_of(
        &fake.requests(),
        &state.bars[0].surface,
    );
    assert_eq!(damage.len(), 1, "one commit for both");
    assert_eq!(
        committed_bytes(&mut state.bars[0].shm_buffer),
        blend(None),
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

    paint_as(&fake, &mut state, PopupEmbed::Composite);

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

    paint(&fake, &mut state, &model(PopupEmbed::Subsurface, &[1]));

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

    paint(&fake, &mut state, &model(PopupEmbed::Composite, &[1]));
    crate::adapters::wayland::dispatch_pointer::handle_pointer_leave(&mut state);

    assert!(rx.try_recv().is_err(), "no leave for a module that is gone");
}

/// An open 20×10 popup owned by module 1 with module 9 as a child at (10, 2), in `embed`.
fn popup_holding(fake: &Fake, embed: PopupEmbed) -> WaylandState {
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
    let mut state = popup_holding(&fake, PopupEmbed::Composite);
    let kind = popup_kind();
    let placement = |state: &WaylandState| {
        state.floating_surfaces[&kind]
            .children
            .placement(ModuleId::new(9))
    };
    let expected = Some(ChildPlacement::new(10, 2, Size::new(4, 4)));

    convert(&fake, &mut state, PopupEmbed::Subsurface);
    let on_subsurface = placement(&state);
    let routed = state.floating_surfaces[&kind]
        .children
        .surfaces()
        .all(|surface| state.surface_to_id.contains_key(surface));
    convert(&fake, &mut state, PopupEmbed::Composite);

    assert_eq!(on_subsurface, expected);
    assert!(routed);
    assert_eq!(placement(&state), expected);
    assert!(state.floating_surfaces[&kind].children.layers().is_some());
    assert!(
        state.surface_to_id.is_empty(),
        "no route of a destroyed subsurface"
    );
}
