//! Fading bars: the alpha multiplier of the root and of every module surface moves in step with
//! the transition, ends opaque, and is reused, dropped or destroyed as the compositor and the
//! bar's life require.

use super::bar_slide::{
    ATTACH, COMMIT, FRAME, after, clock, hide, last_margin, sent, show, top_margins,
};
use crate::adapters::wayland::bar_geometry::BarGeometry;
use crate::adapters::wayland::command::SurfaceCommand;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::handle_cmd;
use crate::adapters::wayland::tests::fixture::wire::{Request, id};
use crate::adapters::wayland::tests::fixture::{Fake, popup_kind, solid};
use cranky_config::domain::{
    BarConfig, BarSize, BarsConfig, Config, Edge, PopupConfig, PopupEmbed,
};
use cranky_module_runtime::ports::SurfaceParent;
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
use cranky_primitives::{DynamicValue, ModuleId, ModuleOptions, MonitorId};
use cranky_render::layout_engine::domain::FloatingKind;
use std::collections::HashMap;
use std::time::Instant;

/// `wp_alpha_modifier_v1.get_surface`, `wp_alpha_modifier_surface_v1.{destroy,set_multiplier}`
/// and `wl_surface.destroy`.
const GET_SURFACE: u16 = 1;
const ALPHA_DESTROY: u16 = 0;
const SET_MULTIPLIER: u16 = 1;
const SURFACE_DESTROY: u16 = 0;

const THICKNESS: u32 = 40;
const HALF: u32 = u32::MAX / 2;

fn animation(kind: &str) -> ModuleOptions {
    ModuleOptions::new(HashMap::from([
        ("kind".to_string(), DynamicValue::String(kind.into())),
        ("duration_ms".to_string(), DynamicValue::Number(200.0)),
        ("easing".to_string(), DynamicValue::String("linear".into())),
    ]))
}

fn bar_of(kind: &str) -> BarConfig {
    BarConfig::default()
        .with_edge(Edge::Top)
        .with_size(BarSize::Pixels(THICKNESS))
        .with_animation(animation(kind))
}

fn config_of(kind: &str, embed: PopupEmbed) -> Config {
    let popup = PopupConfig::default();
    Config::default()
        .with_popup(PopupConfig::new(popup.behavior(), popup.offset(), embed))
        .with_bars(BarsConfig::new(vec![bar_of(kind)]))
}

/// A state with the bar `main` on DP-1 fading as `kind`, with `modules` module surfaces (ids 2..).
fn with_bar(fake: &Fake, kind: &str, modules: u32) -> WaylandState {
    let mut state = fake.state_with(config_of(kind, PopupEmbed::Composite));
    let mut open = fake.bar("DP-1", 1);
    open.geometry = BarGeometry::from_bar(&bar_of(kind), 5);
    for module in 0..modules {
        let surface = fake.module_surface(&open.surface);
        open.canvas
            .children
            .surfaces_map_mut()
            .insert(ModuleId::new(module.saturating_add(2)), surface);
    }
    state.bars.push(open);
    state
}

/// The wire ids of the surfaces of the bar at 0: the root first, then the modules.
fn surfaces(state: &WaylandState) -> Vec<u32> {
    let bar = &state.bars[0];
    let mut modules: Vec<u32> = bar
        .canvas
        .children
        .surfaces_map()
        .values()
        .map(|found| id(&found.surface))
        .collect();
    modules.sort_unstable();
    std::iter::once(id(&bar.surface)).chain(modules).collect()
}

/// The `(alpha object, surface)` pairs `get_surface` made among `requests`.
fn made(fake: &Fake, requests: &[Request]) -> Vec<(u32, u32)> {
    sent(requests, fake.alpha_modifier_id(), GET_SURFACE)
        .iter()
        .map(|request| (request.arg, request.args[1]))
        .collect()
}

/// The multipliers set on `alpha`, in order.
fn multipliers(requests: &[Request], alpha: u32) -> Vec<u32> {
    sent(requests, alpha, SET_MULTIPLIER)
        .iter()
        .map(|request| request.arg)
        .collect()
}

/// The alpha object of `surface` among `made`.
fn alpha_of(made: &[(u32, u32)], surface: u32) -> u32 {
    made.iter()
        .find(|(_, target)| *target == surface)
        .map(|(alpha, _)| *alpha)
        .expect("an alpha object")
}

/// Delivers the compositor's configure to the bar, which asks the app for a render.
fn configure(fake: &Fake, state: &mut WaylandState) {
    cranky_test_utils::block_on(async {
        fake.configure_bar(state, Size::new(10, THICKNESS));
    });
}

fn near(left: u32, right: u32) -> bool {
    left.abs_diff(right) <= 1
}

/// The index of the first request of `opcode` sent to `object`.
fn index_of(requests: &[Request], object: u32, opcode: u16) -> usize {
    requests
        .iter()
        .position(|request| request.object == object && request.opcode == opcode)
        .expect("a request")
}

/// Whether `surface` was unmapped among `requests`.
fn unmaps(requests: &[Request], surface: u32) -> bool {
    sent(requests, surface, ATTACH)
        .iter()
        .any(|request| request.arg == 0)
}

/// The last multiplier set on the alpha object of each of `wires`, in order.
fn last_factors(requests: &[Request], objects: &[(u32, u32)], wires: &[u32]) -> Vec<Option<u32>> {
    wires
        .iter()
        .map(|wire| {
            multipliers(requests, alpha_of(objects, *wire))
                .last()
                .copied()
        })
        .collect()
}

/// One module frame of module 2 on DP-1, parented to `parent`.
fn frame_of(parent: SurfaceParent, module: u32) -> SurfaceCommand {
    SurfaceCommand::new(
        ModuleFrame::new(
            ModuleId::new(module),
            MonitorId::new("DP-1"),
            PlacedBuffer::new(Position::new(0, 0), solid(1, 1, [1; 4])),
        ),
        Some(parent),
    )
}

/// What a fade out of `state`'s bar sent at its start, at 100 ms and at its end.
struct FadeOut {
    started: Vec<Request>,
    middle: Vec<Request>,
    ended: Vec<Request>,
}

impl FadeOut {
    fn run(fake: &Fake, state: &mut WaylandState) -> Self {
        let origin = Instant::now();
        fake.requests();
        hide(state, fake, origin);
        let started = fake.requests();
        state.step_slide(0, &clock(fake, after(origin, 100)));
        let middle = fake.requests();
        state.step_slide(0, &clock(fake, after(origin, 200)));
        let ended = fake.requests();
        Self {
            started,
            middle,
            ended,
        }
    }

    fn all(&self) -> Vec<Request> {
        [&self.started, &self.middle, &self.ended]
            .into_iter()
            .flatten()
            .copied()
            .collect()
    }
}

#[test]
fn a_fade_out_dims_the_root_and_every_module_surface_in_step() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 2);
    let wires = surfaces(&state);

    let run = FadeOut::run(&fake, &mut state);

    let all = run.all();
    let objects = made(&fake, &all);
    assert_eq!(objects.len(), 3, "one alpha object per surface");
    for wire in &wires {
        let factors = multipliers(&all, alpha_of(&objects, *wire));
        assert_eq!(factors.len(), 3, "{factors:?}");
        assert_eq!(factors[0], u32::MAX);
        assert!(near(factors[1], HALF), "{factors:?}");
        assert_eq!(factors[2], u32::MAX, "opaque again at the end");
    }
}

#[test]
fn a_module_surface_is_committed_after_its_dimming() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 2);
    let wires = surfaces(&state);

    let run = FadeOut::run(&fake, &mut state);

    let objects = made(&fake, &run.started);
    for wire in wires.iter().skip(1) {
        let set = index_of(&run.started, alpha_of(&objects, *wire), SET_MULTIPLIER);
        let commit = index_of(&run.started, *wire, COMMIT);
        assert!(set < commit, "surface {wire}");
    }
}

#[test]
fn a_fade_does_not_move_the_bar() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 1);
    let layer = id(&state.bars[0].layer_surface);

    let run = FadeOut::run(&fake, &mut state);

    let margins = top_margins(&run.all(), layer);
    assert_eq!(margins, vec![0], "only the rest margin, once, at the end");
}

#[test]
fn a_faded_out_bar_is_unmapped_and_opaque_again() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 1);
    let wires = surfaces(&state);

    let run = FadeOut::run(&fake, &mut state);

    let objects = made(&fake, &run.started);
    let unmapped = index_of(&run.ended, wires[0], ATTACH);
    let opaque = index_of(&run.ended, alpha_of(&objects, wires[0]), SET_MULTIPLIER);
    assert!(
        unmapped < opaque,
        "never opaque in a commit before the unmap"
    );
    let last = last_factors(&run.ended, &objects, &wires);
    assert_eq!(last, vec![Some(u32::MAX); 2]);
    assert!(state.bars[0].slide.is_none());
}

#[test]
fn a_fade_in_starts_transparent_before_the_bar_is_mapped() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 1);
    let wires = surfaces(&state);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 200)));
    let objects = made(&fake, &fake.requests());

    show(&mut state, &fake, after(origin, 300));
    let started = fake.requests();

    let root_commit = index_of(&started, wires[0], COMMIT);
    for wire in &wires {
        let set = index_of(&started, alpha_of(&objects, *wire), SET_MULTIPLIER);
        assert_eq!(started[set].arg, 0, "transparent first");
        assert!(set < root_commit);
    }
}

#[test]
fn a_fade_in_ends_opaque() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 1);
    let wires = surfaces(&state);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 200)));
    let objects = made(&fake, &fake.requests());
    show(&mut state, &fake, after(origin, 300));
    configure(&fake, &mut state);
    fake.requests();

    state.step_slide(0, &clock(&fake, after(origin, 500)));

    let last = last_factors(&fake.requests(), &objects, &wires);
    assert_eq!(last, vec![Some(u32::MAX); 2]);
}

#[test]
fn a_slide_fade_moves_and_dims_together() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "slide_fade", 1);
    let layer = id(&state.bars[0].layer_surface);
    let root = id(&state.bars[0].surface);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    let objects = made(&fake, &fake.requests());

    state.step_slide(0, &clock(&fake, after(origin, 100)));
    let middle = fake.requests();

    assert_eq!(last_margin(&middle, layer), [-20, 0, 0, 0]);
    let factors = multipliers(&middle, alpha_of(&objects, root));
    assert!(near(factors[0], HALF), "{factors:?}");
}

#[test]
fn a_toggle_mid_fade_turns_around_without_a_jump() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 1);
    let root = id(&state.bars[0].surface);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 50)));
    let before = fake.requests();
    let alpha = alpha_of(&made(&fake, &before), root);
    let last_before = *multipliers(&before, alpha).last().expect("a factor");

    show(&mut state, &fake, after(origin, 50));
    let first_after = multipliers(&fake.requests(), alpha)[0];
    state.step_slide(0, &clock(&fake, after(origin, 100)));

    assert!(
        near(first_after, last_before),
        "{first_after} {last_before}"
    );
    assert_eq!(multipliers(&fake.requests(), alpha).last(), Some(&u32::MAX));
}

#[test]
fn a_second_fade_reuses_the_alpha_objects() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 2);
    let origin = Instant::now();
    let mut all = fake.requests();

    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 200)));
    show(&mut state, &fake, after(origin, 300));
    configure(&fake, &mut state);
    state.step_slide(0, &clock(&fake, after(origin, 500)));
    hide(&mut state, &fake, after(origin, 600));
    all.extend(fake.requests());

    assert_eq!(made(&fake, &all).len(), 3, "not six: already_constructed");
}

#[test]
fn a_module_painted_mid_fade_carries_the_current_multiplier() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 0);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 200)));
    show(&mut state, &fake, after(origin, 300));
    configure(&fake, &mut state);
    state.step_slide(0, &clock(&fake, after(origin, 400)));
    fake.requests();

    handle_cmd(
        &mut state,
        &fake.queue_handle,
        &frame_of(SurfaceParent::Bar, 2),
    )
    .expect("frame");
    let requests = fake.requests();

    let wire = id(&state.bars[0].canvas.children.surfaces_map()[&ModuleId::new(2)].surface);
    let alpha = alpha_of(&made(&fake, &requests), wire);
    let set = index_of(&requests, alpha, SET_MULTIPLIER);
    assert!(near(requests[set].arg, HALF), "{}", requests[set].arg);
    assert!(
        set < index_of(&requests, wire, COMMIT),
        "carried by its buffer's commit"
    );
}

#[test]
fn the_deadline_ends_a_fade_that_got_no_frame_callback() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 1);
    let wires = surfaces(&state);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    let objects = made(&fake, &fake.requests());

    state.expire_slides(after(origin, 300));
    let ended = fake.requests();

    assert!(state.bars[0].slide.is_none());
    assert!(unmaps(&ended, wires[0]));
    let last = last_factors(&ended, &objects, &wires);
    assert_eq!(last, vec![Some(u32::MAX); 2]);
}

#[test]
fn without_the_protocol_a_fade_is_instant_and_reported_once() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 1);
    state.outputs.alpha_modifier = None;
    let root = id(&state.bars[0].surface);
    let origin = Instant::now();
    fake.requests();

    let logs = cranky_test_utils::capture_logs(|| {
        hide(&mut state, &fake, origin);
        show(&mut state, &fake, after(origin, 10));
        hide(&mut state, &fake, after(origin, 20));
    });
    let requests = fake.requests();

    assert!(state.bars[0].slide.is_none());
    assert!(unmaps(&requests, root));
    assert_eq!(sent(&requests, root, FRAME).len(), 0, "no frame callback");
    assert_eq!(made(&fake, &requests).len(), 0);
    assert_eq!(
        logs.matches("needs wp_alpha_modifier_v1").count(),
        1,
        "{logs}"
    );
    assert!(logs.contains("\"none\""), "{logs}");
}

#[test]
fn without_the_protocol_a_slide_fade_slides() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "slide_fade", 1);
    state.outputs.alpha_modifier = None;
    let layer = id(&state.bars[0].layer_surface);
    let origin = Instant::now();
    fake.requests();

    let logs = cranky_test_utils::capture_logs(|| hide(&mut state, &fake, origin));
    state.step_slide(0, &clock(&fake, after(origin, 100)));
    let requests = fake.requests();

    assert_eq!(last_margin(&requests, layer), [-20, 0, 0, 0]);
    assert_eq!(made(&fake, &requests).len(), 0);
    assert_eq!(
        logs.matches("needs wp_alpha_modifier_v1").count(),
        1,
        "{logs}"
    );
    assert!(logs.contains("\"slide\""), "{logs}");
}

#[test]
fn a_kind_changed_mid_transition_applies_to_the_next_one() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "slide_fade", 1);
    let layer = id(&state.bars[0].layer_surface);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 100)));
    let config = config_of("fade", PopupEmbed::Composite);
    state.hub.config_tx().send(config).expect("config");
    fake.requests();

    show(&mut state, &fake, after(origin, 100));
    state.step_slide(0, &clock(&fake, after(origin, 150)));

    assert_eq!(last_margin(&fake.requests(), layer), [-10, 0, 0, 0]);
    assert!(state.bars[0].slide.is_some());
}

#[test]
fn destroying_a_bar_destroys_its_alpha_objects_first() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, "fade", 2);
    let wires = surfaces(&state);
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 100)));
    let objects = made(&fake, &fake.requests());

    state.destroy_all_bars();
    let all = fake.requests();

    for wire in &wires {
        let object = index_of(&all, alpha_of(&objects, *wire), ALPHA_DESTROY);
        assert!(
            object < index_of(&all, *wire, SURFACE_DESTROY),
            "surface {wire}"
        );
    }
}

/// A bar fading in whose popup `kind` is open, on a compositor that embeds popup modules as
/// subsurfaces.
fn fading_in_with_a_popup(fake: &Fake, kind: &FloatingKind) -> WaylandState {
    let mut state = with_bar(fake, "fade", 0);
    state
        .hub
        .config_tx()
        .send(config_of("fade", PopupEmbed::Subsurface))
        .expect("config");
    let origin = Instant::now();
    hide(&mut state, fake, origin);
    state.step_slide(0, &clock(fake, after(origin, 200)));
    show(&mut state, fake, after(origin, 300));
    configure(fake, &mut state);
    let mut popup = fake.floating(Size::new(2, 2), solid(2, 2, [0; 4]));
    popup.configure.mark_configured();
    state.floating_surfaces.insert(kind.clone(), popup);
    state
}

#[test]
fn a_popup_of_the_bar_gets_no_alpha_object() {
    let fake = Fake::new();
    let kind = popup_kind();
    let mut state = fading_in_with_a_popup(&fake, &kind);
    fake.requests();

    let parent = SurfaceParent::Floating(kind.clone());
    handle_cmd(&mut state, &fake.queue_handle, &frame_of(parent, 1)).expect("frame");

    assert_eq!(made(&fake, &fake.requests()).len(), 0);
    let popup = &state.floating_surfaces[&kind];
    assert_eq!(
        popup.children.surfaces_map().len(),
        1,
        "the frame was painted"
    );
    assert!(
        popup
            .children
            .surfaces_map()
            .values()
            .all(|module| module.alpha.is_none())
    );
}

/// A state with the composite bar `main` on DP-1 fading as `kind`, holding the root and module 2.
fn with_composite_bar(fake: &Fake, kind: &str) -> WaylandState {
    use super::composite_bar::{BASE, GREEN, handle, module, root};
    let mut state = fake.state_with(config_of(kind, PopupEmbed::Composite));
    let mut open = fake.composite_bar("DP-1", 1);
    open.geometry = BarGeometry::from_bar(&bar_of(kind), 5);
    state.bars.push(open);
    handle(fake, &mut state, &root(BASE));
    handle(fake, &mut state, &module(2, GREEN));
    state
}

#[test]
fn a_composite_bar_fades_through_one_alpha_object_on_its_root_and_ends_opaque() {
    use super::composite_bar::{GREEN, handle, module};
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake, "fade");
    let root = id(&state.bars[0].surface);
    let origin = Instant::now();
    fake.requests();
    hide(&mut state, &fake, origin);
    let mut all = fake.requests();

    state.step_slide(0, &clock(&fake, after(origin, 100)));
    handle(&fake, &mut state, &module(3, GREEN));
    all.extend(fake.requests());
    state.step_slide(0, &clock(&fake, after(origin, 200)));
    all.extend(fake.requests());

    let objects = made(&fake, &all);
    assert_eq!(objects.len(), 1, "one alpha object: {objects:?}");
    assert_eq!(objects[0].1, root, "on the root");
    let factors = multipliers(&all, objects[0].0);
    assert_eq!(factors.len(), 3, "one set_multiplier a step: {factors:?}");
    assert_eq!(factors[0], u32::MAX);
    assert!(near(factors[1], HALF), "{factors:?}");
    assert_eq!(factors[2], u32::MAX, "opaque at the end");
}

#[test]
fn a_composite_bar_makes_no_subsurface_while_it_fades() {
    use super::composite_bar::{GREEN, handle, module};
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake, "fade");
    let origin = Instant::now();
    fake.requests();
    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 100)));

    handle(&fake, &mut state, &module(3, GREEN));

    let requests = fake.requests();
    assert_eq!(sent(&requests, fake.subcompositor_id(), 1), Vec::new());
    assert!(state.bars[0].canvas.children.subsurfaces().is_none());
}

#[test]
fn a_bar_converted_in_the_middle_of_a_fade_keeps_its_multiplier_on_the_new_subsurfaces() {
    use crate::domain::AppReadModel;
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake, "fade");
    let origin = Instant::now();
    hide(&mut state, &fake, origin);
    state.step_slide(0, &clock(&fake, after(origin, 100)));
    fake.requests();
    let model = {
        let bar = bar_of("fade").with_paint(PopupEmbed::Subsurface);
        let config = Config::default().with_bars(BarsConfig::new(vec![bar]));
        let mut model = AppReadModel::new(config, std::collections::BTreeMap::new());
        model.set_module_ids(vec![ModuleId::new(2)]);
        model
    };

    state.paint_bars(&fake.queue_handle, &model);

    let requests = fake.requests();
    let child = id(&state.bars[0].canvas.children.surfaces_map()[&ModuleId::new(2)].surface);
    let alpha = alpha_of(&made(&fake, &requests), child);
    let set = multipliers(&requests, alpha);
    assert_eq!(set.len(), 1);
    assert!(near(set[0], HALF), "{set:?}");
}
