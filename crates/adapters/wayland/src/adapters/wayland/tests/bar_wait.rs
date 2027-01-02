//! Bars that wait to resize: what the layer surface is asked while the frames of the new size are
//! being painted, and what goes out when the app releases the bar.

use crate::adapters::wayland::bar_resize::RESIZE_BOUND;
use crate::adapters::wayland::command::SurfaceCommand;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::handle_cmd;
use crate::adapters::wayland::tests::bar_resize::{auto_bar, pass, with_bar};
use crate::adapters::wayland::tests::bar_slide::{
    after, clock, hide, last_margin, sent, show, started,
};
use crate::adapters::wayland::tests::fixture::wire::{Request, id};
use crate::adapters::wayland::tests::fixture::{Fake, solid};
use crate::adapters::wayland::tests::unmap_barrier::reply;
use crate::ports::SurfaceWait;
use cranky_config::domain::{
    AxisMargins, BarConfig, BarLayer, BarName, BarSize, BarsConfig, Config, Edge, MarginConfig,
    MarginOffset, Paint, Visibility,
};
use cranky_events::signals::BarSite;
use cranky_module_runtime::ports::SurfaceParent;
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::render::{Measure, ModuleFrame, PlacedBuffer};
use cranky_primitives::{DynamicValue, ModuleId, ModuleOptions, MonitorId};
use std::collections::HashMap;
use std::time::Instant;

/// `wl_surface.{attach,commit,damage_buffer}`.
const ATTACH: u16 = 1;
const COMMIT: u16 = 6;
const DAMAGE_BUFFER: u16 = 9;
/// `zwlr_layer_surface_v1.{set_size,set_margin,set_layer}`.
const SET_SIZE: u16 = 0;
const SET_MARGIN: u16 = 3;
const SET_LAYER: u16 = 8;
/// `wl_subsurface.{set_sync,set_desync}`.
const SET_SYNC: u16 = 4;
const SET_DESYNC: u16 = 5;

const PAINTS: [Paint; 2] = [Paint::Composite, Paint::Subsurface];
const SHORT: u32 = 48;
const TALL: u32 = 60;

/// A frame of `module`, `height` pixels tall, the bar's own when it has no `parent`.
fn frame(
    (module, parent): (u32, Option<SurfaceParent>),
    (height, measure): (u32, Measure),
) -> SurfaceCommand {
    let width = if parent.is_some() { 10 } else { 1000 };
    let buffer = PlacedBuffer::new(
        Position::new(0, 0),
        solid(width, height, colour_of(measure)),
    );
    let frame = ModuleFrame::new(ModuleId::new(module), MonitorId::new("DP-1"), buffer)
        .with_measure(measure);
    SurfaceCommand::new(frame, parent)
}

/// A marked frame differs from the one on screen, so attaching it damages the surface.
const fn colour_of(measure: Measure) -> [u8; 4] {
    match measure {
        Measure::Kept => [9; 4],
        Measure::Changed => [7; 4],
    }
}

fn root(height: u32) -> SurfaceCommand {
    frame((1, None), (height, Measure::Kept))
}

fn child(height: u32) -> SurfaceCommand {
    frame((2, Some(SurfaceParent::Bar)), (height, Measure::Kept))
}

fn give(state: &mut WaylandState, fake: &Fake, command: &SurfaceCommand) {
    handle_cmd(state, &fake.queue_handle, command).expect("handled");
}

fn release(state: &mut WaylandState, fake: &Fake) {
    state.release_bar_wait(0, &clock(fake, Instant::now()));
}

/// A state with `bar` on screen at `thickness`, a root frame attached, its requests drained.
fn on_screen(
    fake: &Fake,
    bar: &BarConfig,
    (paint, thickness): (Paint, u32),
) -> (WaylandState, Config) {
    let (mut state, config) = with_bar(fake, bar);
    if paint == Paint::Composite {
        let geometry = state.bars[0].geometry;
        state.bars[0] = fake.composite_bar("DP-1", 1);
        state.bars[0].geometry = geometry;
    }
    state.hub.config_tx().send(config.clone()).expect("config");
    pass((&mut state, &config), Some(Size::new(1000, thickness)));
    fake.configure_bar(&mut state, Size::new(1000, thickness));
    give(&mut state, fake, &root(thickness));
    assert!(state.bars[0].shows_picture());
    fake.requests();
    (state, config)
}

const fn measured(thickness: u32) -> Size {
    Size::new(1000, thickness)
}

/// The attaches of a buffer to any surface.
fn attaches(requests: &[Request]) -> Vec<Request> {
    requests
        .iter()
        .filter(|request| request.opcode == ATTACH && request.arg != 0)
        .filter(|attach| {
            requests
                .iter()
                .any(|request| request.object == attach.object && request.opcode == DAMAGE_BUFFER)
        })
        .copied()
        .collect()
}

fn position(requests: &[Request], object: u32, opcode: u16) -> usize {
    requests
        .iter()
        .position(|request| request.object == object && request.opcode == opcode)
        .expect("a request")
}

fn waiting(awaited: Option<Size>) -> Vec<SurfaceWait> {
    let site = BarSite::new(BarName::main(), MonitorId::new("DP-1"));
    vec![SurfaceWait::new(site, awaited)]
}

fn surfaces(state: &WaylandState) -> (u32, u32) {
    let bar = &state.bars[0];
    (id(&bar.layer_surface), id(&bar.surface))
}

/// The bar of `layer` waits for the tall size: neither it nor its frame has gone out.
fn keeps_the_resize_back(fake: &Fake, state: &mut WaylandState, layer: u32) {
    assert_eq!(sent(&fake.requests(), layer, SET_SIZE).len(), 0);
    assert_eq!(waiting(Some(Size::new(0, TALL))), state.waiting_bars());
    give(state, fake, &root(TALL));
    assert_eq!(attaches(&fake.requests()).len(), 0, "kept for the release");
}

/// `requests` give the layer surface the tall size and attach one buffer before the only commit
/// of the bar's surface.
fn goes_out_in_one_commit(requests: &[Request], (layer, surface): (u32, u32)) {
    assert_eq!(sent(requests, layer, SET_SIZE)[0].args, [0, TALL, 0, 0]);
    assert_eq!(sent(requests, surface, COMMIT).len(), 1);
    assert_eq!(attaches(requests).len(), 1);
    let commit = position(requests, surface, COMMIT);
    assert!(position(requests, layer, SET_SIZE) < commit);
    assert!(position(requests, surface, ATTACH) < commit);
}

/// A new thickness sends nothing until the release, which sends the size and the buffer of that
/// size in one commit of the bar's surface.
#[test]
fn a_resize_goes_out_with_the_frame_of_its_size_in_one_commit() {
    cranky_test_utils::block_on(async {
        for paint in PAINTS {
            let fake = Fake::new();
            let (mut state, config) = on_screen(&fake, &auto_bar(Edge::Top), (paint, SHORT));
            let (layer, surface) = surfaces(&state);

            let layouts = pass((&mut state, &config), Some(measured(TALL)));

            let bounds = layouts[0][&MonitorId::new("DP-1")];
            assert_eq!(
                bounds.rect().size().height(),
                TALL,
                "the root paints the new size"
            );
            keeps_the_resize_back(&fake, &mut state, layer);

            release(&mut state, &fake);

            goes_out_in_one_commit(&fake.requests(), (layer, surface));
            assert_eq!(state.bars[0].shm_buffer.height(), TALL);
            assert_eq!(state.waiting_bars().len(), 0);
            fake.configure_bar(&mut state, Size::new(1000, TALL));
            assert!(state.bars[0].unconfirmed.is_empty());
        }
    });
}

/// A frame of a new measure that arrives before any render pass is not shown, and the bar is
/// named as waiting for a size nobody has asked for yet.
#[test]
fn an_early_frame_is_kept_and_its_bar_waits() {
    cranky_test_utils::block_on(async {
        for paint in PAINTS {
            let fake = Fake::new();
            let (mut state, _config) = on_screen(&fake, &auto_bar(Edge::Top), (paint, SHORT));
            let (_, surface) = surfaces(&state);

            give(
                &mut state,
                &fake,
                &frame((1, None), (TALL, Measure::Changed)),
            );

            let requests = fake.requests();
            assert_eq!(attaches(&requests).len(), 0);
            assert_eq!(sent(&requests, surface, COMMIT).len(), 0);
            assert_eq!(state.waiting_bars(), waiting(None));
        }
    });
}

/// A bar of fixed size has no size to wait for, whatever its frames say of their measure.
#[test]
fn a_marked_frame_of_a_fixed_bar_is_attached_at_once() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let bar = auto_bar(Edge::Top).with_size(BarSize::Pixels(SHORT));
        let (mut state, _config) = on_screen(&fake, &bar, (Paint::Composite, SHORT));

        give(
            &mut state,
            &fake,
            &frame((1, None), (SHORT, Measure::Changed)),
        );

        assert_eq!(attaches(&fake.requests()).len(), 1);
        assert_eq!(state.waiting_bars().len(), 0);
    });
}

/// A wait started by a frame whose bar ends up at the size it has only attaches the frames.
#[test]
fn a_wait_that_ends_at_the_same_size_attaches_the_kept_frames_alone() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, _config) =
            on_screen(&fake, &auto_bar(Edge::Top), (Paint::Composite, SHORT));
        let (layer, _) = surfaces(&state);
        give(
            &mut state,
            &fake,
            &frame((1, None), (SHORT, Measure::Changed)),
        );
        fake.requests();

        release(&mut state, &fake);

        let requests = fake.requests();
        assert_eq!(attaches(&requests).len(), 1);
        assert_eq!(sent(&requests, layer, SET_SIZE).len(), 0);
    });
}

/// The subsurface is synchronized before the module's commit of `module`, and desynchronized
/// only after the bar's commit at `commit`.
fn synchronized_around(requests: &[Request], module: u32, commit: usize) {
    let sync = requests
        .iter()
        .position(|request| request.opcode == SET_SYNC);
    let desync = requests
        .iter()
        .rposition(|request| request.opcode == SET_DESYNC);
    assert!(sync.expect("synchronized") < position(requests, module, COMMIT));
    assert!(commit < desync.expect("desynchronized"));
}

/// A module that paints at its new place while the bar waits is shown with the size, not before.
#[test]
fn a_module_painted_during_a_wait_is_committed_before_the_bar() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, config) =
            on_screen(&fake, &auto_bar(Edge::Top), (Paint::Subsurface, SHORT));
        let (_, surface) = surfaces(&state);
        pass((&mut state, &config), Some(measured(TALL)));
        give(&mut state, &fake, &child(SHORT));
        give(&mut state, &fake, &root(TALL));
        assert_eq!(attaches(&fake.requests()).len(), 0);

        release(&mut state, &fake);

        let requests = fake.requests();
        let child_attach = attaches(&requests)
            .into_iter()
            .find(|request| request.object != surface)
            .expect("the module's buffer");
        let commit = position(&requests, surface, COMMIT);
        assert!(position(&requests, child_attach.object, COMMIT) < commit);
        synchronized_around(&requests, child_attach.object, commit);
    });
}

/// Composited modules are blended into the one buffer of the release.
#[test]
fn a_composited_module_goes_out_in_the_buffer_of_the_new_size() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, config) = on_screen(&fake, &auto_bar(Edge::Top), (Paint::Composite, SHORT));
        pass((&mut state, &config), Some(measured(TALL)));
        give(&mut state, &fake, &child(SHORT));
        give(&mut state, &fake, &root(TALL));

        release(&mut state, &fake);

        assert_eq!(attaches(&fake.requests()).len(), 1);
        assert_eq!(state.bars[0].shm_buffer.height(), TALL);
    });
}

/// Released with no frame of the new size, the bar asks for the size and shows nothing painted
/// for another one.
#[test]
fn a_release_without_a_frame_of_the_new_size_sends_the_size_alone() {
    cranky_test_utils::block_on(async {
        for paint in PAINTS {
            let fake = Fake::new();
            let (mut state, config) = on_screen(&fake, &auto_bar(Edge::Top), (paint, SHORT));
            let (layer, _) = surfaces(&state);
            pass((&mut state, &config), Some(measured(TALL)));
            give(&mut state, &fake, &root(TALL + 1));
            fake.requests();

            release(&mut state, &fake);

            let requests = fake.requests();
            assert_eq!(sent(&requests, layer, SET_SIZE)[0].args, [0, TALL, 0, 0]);
            assert_eq!(attaches(&requests).len(), 0);
            assert_eq!(state.bars[0].shm_buffer.height(), SHORT);
        }
    });
}

/// Only a new size waits: margins and the layer stretch nothing and go out in the pass.
#[test]
fn margins_and_the_layer_go_out_at_once() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let bar = auto_bar(Edge::Top);
        let (mut state, _config) = on_screen(&fake, &bar, (Paint::Composite, SHORT));
        let (layer, _) = surfaces(&state);
        let axes = AxisMargins::new(MarginOffset::new(7), MarginOffset::new(7));
        let moved = bar
            .with_margin(MarginConfig::new(axes, axes))
            .with_layer(BarLayer::Overlay);
        let config = Config::default().with_bars(BarsConfig::new(vec![moved]));

        pass((&mut state, &config), Some(measured(SHORT)));

        let requests = fake.requests();
        assert_ne!(sent(&requests, layer, SET_MARGIN).len(), 0);
        assert_eq!(sent(&requests, layer, SET_LAYER).len(), 1);
        assert_eq!(state.waiting_bars().len(), 0);
    });
}

/// The configure of a size that a later resize replaced is only acknowledged, and one of a size
/// never asked is the compositor's, which the bar follows.
#[test]
fn a_configure_of_a_replaced_size_changes_nothing() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, config) = on_screen(&fake, &auto_bar(Edge::Top), (Paint::Composite, SHORT));
        for thickness in [TALL, 72] {
            pass((&mut state, &config), Some(measured(thickness)));
            give(&mut state, &fake, &root(thickness));
            release(&mut state, &fake);
        }
        fake.requests();

        fake.configure_bar(&mut state, Size::new(1000, TALL));

        assert_eq!(state.bars[0].height, 72);
        assert_eq!(state.bars[0].shm_buffer.height(), 72);
        assert!(!state.bars[0].unconfirmed.is_empty());
        fake.configure_bar(&mut state, Size::new(1000, 90));
        assert_eq!(state.bars[0].height, 90);
        assert!(state.bars[0].unconfirmed.is_empty());
    });
}

/// A size asked in the middle of a slide places the margin from that size at the slide's position,
/// and the slide keeps its clock.
#[test]
fn a_release_during_a_slide_places_the_bar_from_its_new_size() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let bar = auto_bar(Edge::Top).with_animation(slide());
        let (mut state, config) = on_screen(&fake, &bar, (Paint::Composite, SHORT));
        let (layer, _) = surfaces(&state);
        let origin = Instant::now();
        hide(&mut state, &fake, origin);
        state.step_slide(0, &clock(&fake, after(origin, 200)));
        let barrier = state.bars[0].canvas.content.barrier().cloned();
        show(&mut state, &fake, after(origin, 1000));
        reply(&fake, &mut state, &barrier.expect("a barrier"));
        fake.configure_bar(&mut state, Size::new(1000, SHORT));
        let start = started(&state);
        let deadline = state.next_slide_deadline();
        pass((&mut state, &config), Some(measured(TALL)));
        give(&mut state, &fake, &root(TALL));
        fake.requests();

        state.release_bar_wait(0, &clock(&fake, after(start, 100)));

        let margin = last_margin(&fake.requests(), layer)[0];
        assert_eq!(margin, -30, "half of the new thickness");
        assert_eq!(state.next_slide_deadline(), deadline);
    });
}

fn slide() -> ModuleOptions {
    ModuleOptions::new(HashMap::from([
        ("kind".to_string(), DynamicValue::String("slide".into())),
        ("duration_ms".to_string(), DynamicValue::Number(200.0)),
        ("easing".to_string(), DynamicValue::String("linear".into())),
    ]))
}

/// A hide drops the wait without asking for the size, and the next show asks for it.
#[test]
fn a_hide_keeps_the_waited_size_for_the_next_show() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, config) = on_screen(&fake, &auto_bar(Edge::Top), (Paint::Composite, SHORT));
        let (layer, _) = surfaces(&state);
        pass((&mut state, &config), Some(measured(TALL)));
        let origin = Instant::now();

        hide(&mut state, &fake, origin);

        assert_eq!(sent(&fake.requests(), layer, SET_SIZE).len(), 0);
        assert_eq!(state.waiting_bars().len(), 0);
        assert_eq!(state.bars[0].visibility, Visibility::Hidden);
        show(&mut state, &fake, after(origin, 1000));
        let requests = fake.requests();
        assert_eq!(sent(&requests, layer, SET_SIZE)[0].args, [0, TALL, 0, 0]);
    });
}

/// Passes that ask for the size already waited for are not new changes; content that never
/// settles still stops at the bound.
#[test]
fn only_a_new_size_waited_for_counts_toward_the_bound() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, config) = on_screen(&fake, &auto_bar(Edge::Top), (Paint::Composite, SHORT));
        for _ in 0..=RESIZE_BOUND {
            pass((&mut state, &config), Some(measured(TALL)));
        }
        pass((&mut state, &config), Some(measured(72)));
        assert_eq!(state.waiting_bars(), waiting(Some(Size::new(0, 72))));
        for step in 0..=RESIZE_BOUND {
            pass((&mut state, &config), Some(measured(100 + step)));
        }

        let size = state.waiting_bars()[0].size().expect("a size");

        assert!(size.height() < 100 + RESIZE_BOUND);
    });
}
