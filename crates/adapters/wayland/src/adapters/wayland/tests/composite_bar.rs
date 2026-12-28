//! A bar painted into one buffer: what the root's and the modules' frames commit, the damage of
//! each commit across the two shm slots, and where a popup or a tooltip anchors on a module that
//! is a layer.

use crate::adapters::wayland::command::SurfaceCommand;
use crate::adapters::wayland::floating_anchor::resolve_anchor;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::handle_cmd;
use crate::adapters::wayland::tests::bar_slide::{COMMIT, sent};
use crate::adapters::wayland::tests::fixture::wire::{Request, damage_of, id};
use crate::adapters::wayland::tests::fixture::{Fake, committed_bytes, show_request, solid};
use cranky_config::domain::Paint;
use cranky_module_runtime::ports::SurfaceParent;
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer, RenderBuffer};
use cranky_primitives::{ModuleId, MonitorId};

/// `wl_subcompositor.get_subsurface`.
const GET_SUBSURFACE: u16 = 1;

const ROOT: u32 = 1;
const MODULE: u32 = 2;
pub(super) const BASE: [u8; 4] = [5, 5, 5, 255];
pub(super) const GREEN: [u8; 4] = [0, 9, 0, 255];
pub(super) const BLUE: [u8; 4] = [9, 0, 0, 255];

/// Module `module`'s frame of `buffer` at `x` on DP-1, parented to `parent`.
pub(super) fn frame(
    (module, parent): (u32, Option<SurfaceParent>),
    x: i32,
    buffer: RenderBuffer,
) -> SurfaceCommand {
    SurfaceCommand::new(
        ModuleFrame::new(
            ModuleId::new(module),
            MonitorId::new("DP-1"),
            PlacedBuffer::new(Position::new(x, 0), buffer),
        ),
        parent,
    )
}

/// The root's frame: 8×2 of `pixel`.
pub(super) fn root(pixel: [u8; 4]) -> SurfaceCommand {
    frame((ROOT, None), 0, solid(8, 2, pixel))
}

/// Module 2's frame: 2×1 of `pixel` at `x` over the bar.
pub(super) fn module(x: i32, pixel: [u8; 4]) -> SurfaceCommand {
    frame((MODULE, Some(SurfaceParent::Bar)), x, solid(2, 1, pixel))
}

/// A state with a composite bar on DP-1.
pub(super) fn with_composite_bar(fake: &Fake) -> WaylandState {
    let mut state = fake.state(Paint::Composite);
    state.bars.push(fake.composite_bar("DP-1", 1));
    state
}

pub(super) fn handle(fake: &Fake, state: &mut WaylandState, cmd: &SurfaceCommand) {
    handle_cmd(state, &fake.queue_handle, cmd).expect("handled");
}

/// The blend of an 8×2 base of `BASE` with a 2×1 `pixel` layer at `x`, bytes.
fn blend(layer: Option<(i32, [u8; 4])>) -> Vec<u8> {
    let mut pixels = [BASE; 16];
    if let Some((x, pixel)) = layer {
        let start = usize::try_from(x).unwrap();
        for covered in pixels.iter_mut().skip(start).take(2) {
            *covered = pixel;
        }
    }
    pixels.concat()
}

/// How many commits of the bar's layer surface `requests` hold.
fn commits(state: &WaylandState, requests: &[Request]) -> usize {
    sent(requests, id(&state.bars[0].surface), COMMIT).len()
}

#[test]
fn a_composite_bar_commits_its_layer_surface_alone_and_makes_no_subsurface() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    fake.requests();

    handle(&fake, &mut state, &root(BASE));
    handle(&fake, &mut state, &module(2, GREEN));

    let requests = fake.requests();
    assert_eq!(commits(&state, &requests), 2);
    assert_eq!(
        sent(&requests, fake.subcompositor_id(), GET_SUBSURFACE),
        Vec::new()
    );
    assert_eq!(
        committed_bytes(&mut state.bars[0].shm_buffer),
        blend(Some((2, GREEN)))
    );
    assert!(state.bars[0].canvas.children.subsurfaces().is_none());
}

#[test]
fn the_damage_of_a_module_frame_is_the_rectangle_it_covers_and_covered() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    handle(&fake, &mut state, &root(BASE));
    handle(&fake, &mut state, &module(2, GREEN));
    handle(&fake, &mut state, &module(2, BLUE));
    fake.requests();

    handle(&fake, &mut state, &module(2, GREEN));
    let same_place = damage_of(&fake.requests(), &state.bars[0].surface);
    handle(&fake, &mut state, &module(5, GREEN));
    let moved = damage_of(&fake.requests(), &state.bars[0].surface);

    assert_eq!(same_place, vec![[2, 0, 2, 1]], "its own rectangle only");
    assert_eq!(moved, vec![[2, 0, 5, 1]], "where it was, where it is");
}

#[test]
fn the_slot_written_next_gets_the_previous_damage_too() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    for cmd in [root(BASE), module(2, GREEN), module(2, BLUE)] {
        handle(&fake, &mut state, &cmd);
    }

    // The slot of this commit last held the frame with the module at x 2.
    handle(&fake, &mut state, &module(5, GREEN));
    handle(&fake, &mut state, &module(5, BLUE));

    let shm = &mut state.bars[0].shm_buffer;
    assert_eq!(committed_bytes(shm), blend(Some((5, BLUE))));
    let other_slot = blend(Some((5, GREEN)));
    assert_eq!(shm.mmap_mut().to_vec(), other_slot);
}

#[test]
fn a_root_of_another_size_damages_the_whole_bar_for_two_commits() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    for cmd in [
        root(BASE),
        module(0, GREEN),
        module(0, BLUE),
        module(0, GREEN),
    ] {
        handle(&fake, &mut state, &cmd);
    }
    fake.requests();

    handle(
        &fake,
        &mut state,
        &frame((ROOT, None), 0, solid(4, 2, BASE)),
    );
    handle(&fake, &mut state, &module(0, BLUE));
    handle(&fake, &mut state, &module(0, GREEN));

    let damage = damage_of(&fake.requests(), &state.bars[0].surface);
    assert_eq!(damage, vec![[0, 0, 4, 2], [0, 0, 4, 2], [0, 0, 2, 1]]);
}

#[test]
fn a_root_frame_equal_to_the_one_held_is_dropped_and_another_damages_the_whole_bar() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    for cmd in [
        root(BASE),
        module(2, GREEN),
        module(2, BLUE),
        module(2, GREEN),
    ] {
        handle(&fake, &mut state, &cmd);
    }
    fake.requests();

    handle(&fake, &mut state, &root(BASE));
    let dropped = commits(&state, &fake.requests());
    handle(&fake, &mut state, &root([6, 6, 6, 255]));
    let changed = damage_of(&fake.requests(), &state.bars[0].surface);

    assert_eq!(dropped, 0);
    assert_eq!(changed, vec![[0, 0, 8, 2]]);
}

#[test]
fn a_layer_before_the_root_commits_nothing_and_shows_once_the_root_comes() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    fake.requests();

    handle(&fake, &mut state, &module(2, GREEN));
    let before = commits(&state, &fake.requests());
    handle(&fake, &mut state, &root(BASE));

    assert_eq!(before, 0);
    assert_eq!(
        committed_bytes(&mut state.bars[0].shm_buffer),
        blend(Some((2, GREEN)))
    );
}

/// The anchor rect `(x, y, width, height)` a popup owned by module 2 gets on DP-1 from a rect at
/// (2, 3) of 5×6 in module 2.
fn popup_anchor(state: &WaylandState) -> Option<(i32, i32, i32, i32)> {
    let owner = cranky_render::layout_engine::domain::PopupTarget::new(
        ModuleId::new(MODULE),
        MonitorId::new("DP-1"),
    );
    let kind = cranky_render::layout_engine::domain::FloatingKind::Popup(owner);
    let rect = Rect::new(Position::new(2, 3), Size::new(5, 6));
    let request = show_request(kind, solid(1, 1, [0; 4]), None).with_anchor_rect(Some(rect));
    resolve_anchor(state, &request).map(|anchor| {
        (
            anchor.anchor_x,
            anchor.anchor_y,
            anchor.anchor_w,
            anchor.anchor_h,
        )
    })
}

#[test]
fn a_popup_anchors_on_the_rectangle_of_a_composited_module_as_on_a_subsurface() {
    let fake = Fake::new();
    let mut composite = with_composite_bar(&fake);
    handle(&fake, &mut composite, &module(30, GREEN));
    let mut subsurface = fake.state(Paint::Subsurface);
    let mut bar = fake.bar("DP-1", 1);
    let mut surface = fake.module_surface(&bar.surface);
    surface.x = 30;
    bar.canvas
        .children
        .surfaces_map_mut()
        .insert(ModuleId::new(MODULE), surface);
    subsurface.bars.push(bar);

    let composited = popup_anchor(&composite);
    let on_subsurface = popup_anchor(&subsurface);

    assert_eq!(composited, Some((32, 0, 5, 1)));
    assert_eq!(composited, on_subsurface);
}

#[test]
fn a_tooltip_on_a_composited_module_uses_the_bar_local_pointer_position() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    state.bars[0].height = 24;
    handle(&fake, &mut state, &module(30, GREEN));
    state.pointer_surface = Some(state.bars[0].surface.clone());
    state.pointer_pos = (35.0, 0.0);

    let anchor = crate::adapters::wayland::tooltip_anchor::resolve_tooltip_anchor(&state)
        .expect("a tooltip anchor");

    // Already bar-local: the module's origin is not added a second time.
    assert_eq!((anchor.anchor_x, anchor.anchor_y), (35, 24));
}

#[test]
fn a_composite_bar_shown_again_attaches_its_last_committed_frame() {
    use crate::adapters::wayland::tests::bar_slide::ATTACH;
    use crate::adapters::wayland::types::Resume;
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    for cmd in [root(BASE), module(2, GREEN), module(2, BLUE)] {
        handle(&fake, &mut state, &cmd);
    }
    (state.bars[0].width, state.bars[0].height) = (8, 2);
    let front = id(state.bars[0].shm_buffer.front_buffer());
    fake.requests();
    state.bars[0].resume = Resume::LastFrame;

    state.attach_held_frames(0, &fake.queue_handle);

    let requests = fake.requests();
    let attached: Vec<u32> = sent(&requests, id(&state.bars[0].surface), ATTACH)
        .iter()
        .map(|request| request.arg)
        .collect();
    assert_eq!(attached, vec![front]);
    let bytes = state.bars[0].shm_buffer.mmap_mut().to_vec();
    assert_eq!(
        bytes,
        blend(Some((2, GREEN))),
        "the other slot is one commit behind"
    );
}

#[test]
fn a_module_frame_held_while_the_bar_is_hidden_is_composed_once_it_is_shown() {
    use cranky_config::domain::Visibility;
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    handle(&fake, &mut state, &root(BASE));
    state.bars[0].visibility = Visibility::Hidden;
    fake.requests();

    handle(&fake, &mut state, &module(2, GREEN));
    let while_hidden = commits(&state, &fake.requests());
    state.bars[0].visibility = Visibility::Shown;
    state.attach_held_frames(0, &fake.queue_handle);

    assert_eq!(while_hidden, 0, "nothing is committed to a hidden bar");
    assert_eq!(
        committed_bytes(&mut state.bars[0].shm_buffer),
        blend(Some((2, GREEN)))
    );
}

/// A span as it was created: its name, its level and the names of its fields.
type SpanRecord = (String, tracing::Level, Vec<String>);

/// Records the name, level and field names of every span created.
#[derive(Clone, Default)]
struct SpanCollector {
    spans: std::sync::Arc<std::sync::Mutex<Vec<SpanRecord>>>,
}

impl tracing::Subscriber for SpanCollector {
    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, attributes: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        let metadata = attributes.metadata();
        let fields = metadata
            .fields()
            .iter()
            .map(|field| field.name().to_string())
            .collect();
        let entry = (metadata.name().to_string(), *metadata.level(), fields);
        self.spans.lock().unwrap().push(entry);
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, _event: &tracing::Event<'_>) {}

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

#[test]
fn each_compose_runs_inside_a_trace_span_with_the_bar_the_output_and_the_damage() {
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    let collector = SpanCollector::default();

    tracing::subscriber::with_default(collector.clone(), || {
        handle(&fake, &mut state, &root(BASE));
        handle(&fake, &mut state, &module(2, GREEN));
    });

    let spans = collector.spans.lock().unwrap().clone();
    let fields: Vec<String> = ["bar", "output", "x", "y", "width", "height"]
        .map(String::from)
        .to_vec();
    let composes: Vec<_> = spans
        .iter()
        .filter(|(name, _, _)| name == "compose_bar")
        .collect();
    assert_eq!(composes.len(), 2, "one span per compose");
    for (_, level, found) in composes {
        assert_eq!(*level, tracing::Level::TRACE);
        assert_eq!(found, &fields);
    }
}

/// A composite bar shown at a new size maps nothing until its root is painted at that size: a
/// module frame alone would be blended into the root of the old one.
#[test]
fn a_composite_bar_shown_at_a_new_size_waits_for_its_root() {
    use crate::adapters::wayland::tests::bar_slide::ATTACH;
    use crate::adapters::wayland::types::Resume;
    let fake = Fake::new();
    let mut state = with_composite_bar(&fake);
    handle(&fake, &mut state, &root(BASE));
    (state.bars[0].width, state.bars[0].height) = (8, 4);
    state.bars[0].resume = Resume::LastFrame;
    let surface = id(&state.bars[0].surface);
    fake.requests();

    handle(&fake, &mut state, &module(2, GREEN));
    state.attach_held_frames(0, &fake.queue_handle);
    assert_eq!(sent(&fake.requests(), surface, ATTACH).len(), 0);
    handle(
        &fake,
        &mut state,
        &frame((ROOT, None), 0, solid(8, 4, BASE)),
    );

    assert!(state.bars[0].held.is_empty());
    assert_eq!(state.bars[0].resume, Resume::Nothing);
    assert_eq!(state.bars[0].shm_buffer.height(), 4);
}
