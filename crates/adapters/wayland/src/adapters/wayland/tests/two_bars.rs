//! Two bars on one output: each frame, popup and teardown finds its own bar by (bar, output), never
//! by the output alone.

use crate::adapters::wayland::command::SurfaceCommand;
use crate::adapters::wayland::floating_anchor::{FloatingParentRole, resolve_anchor};
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::handle_cmd;
use crate::adapters::wayland::tests::fixture::pointer::drain;
use crate::adapters::wayland::tests::fixture::wire::{Request, id};
use crate::adapters::wayland::tests::fixture::{Fake, show_request, solid};
use cranky_config::domain::PopupEmbed;
use cranky_events::core::{InteractionEvent, SurfaceKind, SurfaceLifecycleEvent};
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
use cranky_primitives::{BarName, ModuleId, MonitorId};
use cranky_render::layout_engine::domain::{FloatingKind, PopupTarget};

fn side() -> BarName {
    BarName::new("side").expect("a valid bar name")
}

/// A state with the bars `main` and `side` on DP-1, `side` 5 high.
fn with_two_bars(fake: &Fake) -> WaylandState {
    let mut state = fake.state(PopupEmbed::Composite);
    state.bars.push(fake.bar_of((BarName::main(), "DP-1"), 1));
    let mut other = fake.bar_of((side(), "DP-1"), 1);
    other.height = 5;
    state.bars.push(other);
    state
}

/// Module 2's bar frame on `monitor`, painted for `bar`.
fn root_frame(bar: BarName, monitor: &str) -> SurfaceCommand {
    let frame = ModuleFrame::new(
        ModuleId::new(2),
        MonitorId::new(monitor),
        PlacedBuffer::new(Position::new(0, 0), solid(3, 2, [1; 4])),
    );
    SurfaceCommand::new(frame.with_bar(bar), None)
}

/// A root frame lands on the surface of its own bar and routes the pointer to its module, while the
/// other bar on the same output keeps its buffer.
#[test]
fn a_frame_is_painted_into_the_bar_it_names() {
    let fake = Fake::new();
    let mut state = with_two_bars(&fake);

    handle_cmd(&mut state, &fake.queue_handle, &root_frame(side(), "DP-1")).expect("frame");

    let (main_bar, side_bar) = (&state.bars[0], &state.bars[1]);
    assert_eq!(
        (side_bar.shm_buffer.width(), side_bar.shm_buffer.height()),
        (3, 2)
    );
    assert_eq!(
        (main_bar.shm_buffer.width(), main_bar.shm_buffer.height()),
        (1, 1)
    );
    let route = (ModuleId::new(2), MonitorId::new("DP-1"), SurfaceKind::Bar);
    assert_eq!(state.surface_to_id.get(&side_bar.surface), Some(&route));
    assert_eq!(state.surface_to_id.get(&main_bar.surface), None);
}

/// A frame for a bar that has no surface on that output is dropped, though another bar has one
/// there.
#[test]
fn a_frame_for_a_bar_missing_on_its_output_is_dropped() {
    let fake = Fake::new();
    let mut state = fake.state(PopupEmbed::Composite);
    state.bars.push(fake.bar_of((BarName::main(), "DP-1"), 1));
    state.bars.push(fake.bar_of((side(), "DP-2"), 1));

    handle_cmd(&mut state, &fake.queue_handle, &root_frame(side(), "DP-1")).expect("dropped");

    assert!(state.surface_to_id.is_empty());
    assert_eq!(state.bars[0].shm_buffer.width(), 1);
    assert_eq!(state.bars[1].shm_buffer.width(), 1);
}

/// A popup anchors on the layer surface and the height of the bar its owner is in.
#[test]
fn a_popup_anchors_on_the_bar_of_its_owner() {
    let fake = Fake::new();
    let state = with_two_bars(&fake);
    let rect = Rect::new(Position::new(2, 3), Size::new(5, 6));
    let anchor_of = |bar: BarName| {
        let target = PopupTarget::new(ModuleId::new(1), MonitorId::new("DP-1")).with_bar(bar);
        let request = show_request(FloatingKind::Popup(target), solid(1, 1, [0; 4]), None)
            .with_anchor_rect(Some(rect));
        resolve_anchor(&state, &request).expect("anchor")
    };

    let (main_anchor, side_anchor) = (anchor_of(BarName::main()), anchor_of(side()));

    assert_eq!(main_anchor.anchor_h, 1);
    assert_eq!(side_anchor.anchor_h, 5);
    let FloatingParentRole::Layer(main_layer) = main_anchor.parent_role else {
        panic!("a top-level popup parents to a layer surface");
    };
    let FloatingParentRole::Layer(side_layer) = side_anchor.parent_role else {
        panic!("a top-level popup parents to a layer surface");
    };
    assert_eq!(main_layer, state.bars[0].layer_surface);
    assert_eq!(side_layer, state.bars[1].layer_surface);
}

/// A popup of `side` on `monitor`, owned by module 5.
fn side_popup(monitor: &str) -> FloatingKind {
    let target = PopupTarget::new(ModuleId::new(5), MonitorId::new(monitor));
    FloatingKind::Popup(target.with_bar(side()))
}

/// What a test needs of the wire ids of the surfaces that go, and of one that stays.
struct Ids {
    popup: u32,
    subsurface: u32,
    layer: u32,
    kept_popup: u32,
    kept_layer: u32,
}

/// `with_two_bars`, plus `side` on DP-2 with a module surface, and a popup of `side` on each output.
fn with_popups_and_a_second_output(fake: &Fake) -> (WaylandState, Ids) {
    let mut state = with_two_bars(fake);
    state.bars.push(fake.bar_of((side(), "DP-2"), 1));
    let module = fake.module_surface(&state.bars[1].surface);
    let (subsurface, layer) = (id(&module.subsurface), id(&state.bars[1].layer_surface));
    state.bars[1]
        .canvas
        .children
        .surfaces_map_mut()
        .insert(ModuleId::new(2), module);
    let popup_on = |monitor: &str, state: &mut WaylandState| {
        let floating = fake.floating(Size::new(2, 2), solid(2, 2, [0; 4]));
        let popup = id(&floating.xdg_popup);
        state
            .floating_surfaces
            .insert(side_popup(monitor), floating);
        popup
    };
    let ids = Ids {
        popup: popup_on("DP-1", &mut state),
        subsurface,
        layer,
        kept_popup: popup_on("DP-2", &mut state),
        kept_layer: id(&state.bars[2].layer_surface),
    };
    (state, ids)
}

/// The `(bar, output)` of every bar `state` has.
fn sites(state: &WaylandState) -> Vec<(&str, &str)> {
    let sites = state.bars.iter();
    sites
        .map(|bar| (bar.bar_name.as_str(), bar.output_name.as_str()))
        .collect()
}

/// Where in `requests` something was first sent to the object `wanted`.
fn first_request(requests: &[Request], wanted: u32) -> Option<usize> {
    requests.iter().position(|request| request.object == wanted)
}

/// Removing one output takes down every bar on it, each bar's popups first, then its module
/// surfaces, then its layer surface, and leaves the bars and popups of other outputs alone.
#[test]
fn an_output_going_away_takes_down_its_bars_popups_first() {
    let fake = Fake::new();
    let (mut state, ids) = with_popups_and_a_second_output(&fake);
    fake.requests();

    state.destroy_bars_on("DP-1");

    assert_eq!(sites(&state), vec![("side", "DP-2")]);
    assert!(!state.floating_surfaces.contains_key(&side_popup("DP-1")));
    assert!(state.floating_surfaces.contains_key(&side_popup("DP-2")));
    let requests = fake.requests();
    let popup_at = first_request(&requests, ids.popup);
    let module_at = first_request(&requests, ids.subsurface);
    assert!(popup_at.is_some() && popup_at < module_at, "{requests:?}");
    assert!(
        module_at < first_request(&requests, ids.layer),
        "{requests:?}"
    );
    assert_eq!(first_request(&requests, ids.kept_popup), None);
    assert_eq!(first_request(&requests, ids.kept_layer), None);
}

/// Every bar on an output takes the output's new scale, not just the first.
#[test]
fn an_output_scale_reaches_every_bar_on_it() {
    use wayland_client::protocol::wl_output;
    let fake = Fake::new();
    let mut state = with_two_bars(&fake);
    state.outputs.push(fake.output_info(7, "DP-1"));
    let output = state.outputs[0].output.clone();

    fake.deliver(&mut state, (&output, wl_output::Event::Scale { factor: 2 }));

    assert_eq!(state.bars[0].scale, 2);
    assert_eq!(state.bars[1].scale, 2);
}

/// An output going away tells the owner of each popup and panel it destroys, so no module keeps
/// believing one is open; the tooltip has no owner to tell.
#[test]
fn an_output_going_away_tells_the_owners_their_floating_surfaces_closed() {
    let fake = Fake::new();
    let (mut state, _) = with_popups_and_a_second_output(&fake);
    let panel = FloatingKind::Panel(
        PopupTarget::new(ModuleId::new(6), MonitorId::new("DP-1")).with_bar(side()),
    );
    let floating = fake.floating(Size::new(2, 2), solid(2, 2, [0; 4]));
    state.floating_surfaces.insert(panel, floating);
    let mut rx = state.hub.pointer_router().tap();

    state.destroy_bars_on("DP-1");

    let dismissed = |module: u32, event| {
        (
            ModuleId::new(module),
            MonitorId::new("DP-1"),
            InteractionEvent::Lifecycle(event),
        )
    };
    let mut sent = drain(&mut rx);
    sent.sort_by_key(|message| message.0.value());
    assert_eq!(
        sent,
        vec![
            dismissed(5, SurfaceLifecycleEvent::PopupDismissed),
            dismissed(6, SurfaceLifecycleEvent::PanelDismissed),
        ]
    );
}
