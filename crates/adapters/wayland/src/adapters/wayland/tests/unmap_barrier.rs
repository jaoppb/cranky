//! A configure that crosses an unmap on the wire: the compositor has discarded it, so it must not
//! be acknowledged or acted on, however late it is read and whatever the surface is asked to do by
//! then.

use crate::adapters::wayland::command::SurfaceCommand;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::handle_cmd;
use crate::adapters::wayland::tests::bar_slide::{after, hide, show, states, with_bar};
use crate::adapters::wayland::tests::fixture::wire::{Request, id};
use crate::adapters::wayland::tests::fixture::{Fake, solid};
use crate::adapters::wayland::types::ConfigureGate;
use crate::adapters::wayland::unmap_barrier::UnmapSync;
use cranky_config::domain::{Edge, Paint, Visibility};
use cranky_primitives::geometry::Position;
use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
use cranky_primitives::{ModuleId, MonitorId};
use std::time::Instant;
use wayland_client::Dispatch;
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    self, ZwlrLayerSurfaceV1,
};

/// `wl_surface.attach` and `zwlr_layer_surface_v1.ack_configure`.
const ATTACH: u16 = 1;
const ACK_CONFIGURE: u16 = 6;
/// `wl_display` and its `sync`.
const DISPLAY: u32 = 1;
const SYNC: u16 = 0;

/// A configure that leaves the size to the client, so no resize and no render follows.
fn configure(fake: &Fake, state: &mut WaylandState, (surface, serial): (&ZwlrLayerSurfaceV1, u32)) {
    let event = zwlr_layer_surface_v1::Event::Configure {
        serial,
        width: 0,
        height: 0,
    };
    fake.deliver(state, (surface, event));
}

/// The compositor's reply to the sync `callback`.
pub(super) fn reply(fake: &Fake, state: &mut WaylandState, callback: &WlCallback) {
    <WaylandState as Dispatch<WlCallback, UnmapSync>>::event(
        state,
        callback,
        wl_callback::Event::Done { callback_data: 0 },
        &UnmapSync,
        fake.connection(),
        &fake.queue_handle,
    );
}

fn paint(fake: &Fake, state: &mut WaylandState) {
    let buffer = PlacedBuffer::new(Position::new(0, 0), solid(1, 1, [1; 4]));
    let frame = ModuleFrame::new(ModuleId::new(1), MonitorId::new("DP-1"), buffer);
    let command = SurfaceCommand::new(frame, None);
    handle_cmd(state, &fake.queue_handle, &command).expect("painted");
}

fn toggle(fake: &Fake, state: &mut WaylandState, visibility: Visibility) {
    state.apply_bar_states(&states(visibility), &fake.queue_handle);
}

/// The serials acknowledged on `surface`.
fn acks(requests: &[Request], surface: u32) -> Vec<u32> {
    requests
        .iter()
        .filter(|request| request.object == surface && request.opcode == ACK_CONFIGURE)
        .map(|request| request.arg)
        .collect()
}

fn attaches(requests: &[Request], surface: u32) -> usize {
    requests
        .iter()
        .filter(|request| request.object == surface && request.opcode == ATTACH)
        .count()
}

fn syncs(requests: &[Request]) -> usize {
    requests
        .iter()
        .filter(|request| request.object == DISPLAY && request.opcode == SYNC)
        .count()
}

/// A state with a bar the compositor configured and that has a frame on it.
fn with_painted_bar(fake: &Fake) -> (WaylandState, ZwlrLayerSurfaceV1) {
    let mut state = fake.state(Paint::Composite);
    state.bars.push(fake.composite_bar("DP-1", 1));
    let layer_surface = state.bars[0].layer_surface.clone();
    configure(fake, &mut state, (&layer_surface, 1));
    paint(fake, &mut state);
    (state, layer_surface)
}

fn barrier_of(state: &WaylandState) -> WlCallback {
    state.bars[0]
        .canvas
        .content
        .barrier()
        .expect("a barrier")
        .clone()
}

/// A painted bar hidden and shown again, the configure the hide discarded just read, and what
/// that read sent.
fn read_a_discarded_configure(fake: &Fake) -> (WaylandState, ZwlrLayerSurfaceV1, Vec<Request>) {
    let (mut state, layer_surface) = with_painted_bar(fake);
    fake.requests();
    toggle(fake, &mut state, Visibility::Hidden);
    assert_eq!(syncs(&fake.requests()), 1);
    toggle(fake, &mut state, Visibility::Shown);
    configure(fake, &mut state, (&layer_surface, 3));
    let sent = fake.requests();
    (state, layer_surface, sent)
}

/// The configure read after a hide and a show, but sent before them, is not acknowledged, puts
/// nothing on the bar and leaves it waiting.
#[test]
fn a_configure_sent_before_a_hide_is_ignored_once_the_bar_is_shown_again() {
    let fake = Fake::new();

    let (state, layer_surface, sent) = read_a_discarded_configure(&fake);

    assert_eq!(acks(&sent, id(&layer_surface)), Vec::<u32>::new());
    assert_eq!(attaches(&sent, id(&state.bars[0].surface)), 0);
    assert_eq!(state.bars[0].configure, ConfigureGate::Pending);
}

/// The configure read after the reply to the unmap's sync is acknowledged and puts the bar back.
#[test]
fn the_configure_after_the_reply_to_the_sync_shows_the_bar_again() {
    let fake = Fake::new();
    let (mut state, layer_surface, _) = read_a_discarded_configure(&fake);
    let barrier = barrier_of(&state);

    reply(&fake, &mut state, &barrier);
    configure(&fake, &mut state, (&layer_surface, 4));

    let sent = fake.requests();
    assert_eq!(acks(&sent, id(&layer_surface)), vec![4]);
    assert_eq!(attaches(&sent, id(&state.bars[0].surface)), 1);
    assert_eq!(state.bars[0].configure, ConfigureGate::Configured);
}

/// The reply to the sync of an earlier hide does not vouch for configures sent before a later one.
#[test]
fn the_reply_of_an_earlier_unmap_leaves_the_barrier_of_the_last_one_up() {
    let fake = Fake::new();
    let (mut state, layer_surface) = with_painted_bar(&fake);
    toggle(&fake, &mut state, Visibility::Hidden);
    let first = barrier_of(&state);
    toggle(&fake, &mut state, Visibility::Shown);
    reply(&fake, &mut state, &first);
    configure(&fake, &mut state, (&layer_surface, 2));
    toggle(&fake, &mut state, Visibility::Hidden);
    toggle(&fake, &mut state, Visibility::Shown);
    fake.requests();

    reply(&fake, &mut state, &first);
    configure(&fake, &mut state, (&layer_surface, 3));

    assert_eq!(
        acks(&fake.requests(), id(&layer_surface)),
        Vec::<u32>::new()
    );
}

/// A bar hidden before it ever had a buffer loses no configure to the unmapping, and may get no
/// other: it keeps the one it has, and one that comes all the same is acknowledged.
#[test]
fn a_bar_that_never_had_a_buffer_raises_no_barrier() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        state.bars.push(fake.composite_bar("DP-1", 1));
        let layer_surface = state.bars[0].layer_surface.clone();
        configure(&fake, &mut state, (&layer_surface, 1));
        fake.requests();

        toggle(&fake, &mut state, Visibility::Hidden);
        toggle(&fake, &mut state, Visibility::Shown);
        configure(&fake, &mut state, (&layer_surface, 2));

        let requests = fake.requests();
        assert_eq!(syncs(&requests), 0);
        assert_eq!(acks(&requests, id(&layer_surface)), vec![2]);
    });
}

/// A sliding bar is unmapped when its slide out ends, not when it starts.
#[test]
fn the_end_of_a_slide_out_raises_the_barrier() {
    let fake = Fake::new();
    let mut state = with_bar(&fake, Edge::Top);
    let layer_surface = state.bars[0].layer_surface.clone();
    configure(&fake, &mut state, (&layer_surface, 1));
    paint(&fake, &mut state);
    let origin = Instant::now();
    fake.requests();

    hide(&mut state, &fake, origin);
    assert_eq!(syncs(&fake.requests()), 0, "still mapped");
    state.finish_slide(0);
    assert_eq!(syncs(&fake.requests()), 1);
    show(&mut state, &fake, after(origin, 1000));
    configure(&fake, &mut state, (&layer_surface, 2));

    assert_eq!(
        acks(&fake.requests(), id(&layer_surface)),
        Vec::<u32>::new()
    );
}

/// A state whose bar has a mapped backdrop that was unmapped and asked to map again, with the
/// backdrop's layer surface.
fn with_remapped_backdrop(fake: &Fake) -> (WaylandState, ZwlrLayerSurfaceV1) {
    let mut state = fake.state(Paint::Composite);
    state.bars.push(fake.composite_bar("DP-1", 1));
    let mut backdrop = fake.backdrop();
    backdrop.request_map();
    let layer_surface = backdrop.layer_surface().clone();
    state.bars[0].backdrop = Some(backdrop);
    configure(fake, &mut state, (&layer_surface, 1));
    state.unmap_backdrop(0);
    let backdrop = state.bars[0].backdrop.as_mut().expect("a backdrop");
    backdrop.request_map();
    fake.requests();
    (state, layer_surface)
}

/// A backdrop is unmapped and mapped again with its bar, and has the same barrier.
#[test]
fn a_backdrop_ignores_a_configure_sent_before_it_was_unmapped() {
    let fake = Fake::new();
    let (mut state, layer_surface) = with_remapped_backdrop(&fake);

    configure(&fake, &mut state, (&layer_surface, 2));

    assert_eq!(fake.requests(), Vec::new());
}

/// The backdrop's configure after the reply to its sync maps it again.
#[test]
fn a_backdrop_is_mapped_again_by_the_configure_after_the_reply() {
    let fake = Fake::new();
    let (mut state, layer_surface) = with_remapped_backdrop(&fake);
    let backdrop = state.bars[0].backdrop.as_ref().expect("a backdrop");
    let surface = id(backdrop.surface());
    let barrier = backdrop.content.barrier().expect("a barrier").clone();

    reply(&fake, &mut state, &barrier);
    configure(&fake, &mut state, (&layer_surface, 3));

    let sent = fake.requests();
    assert_eq!(acks(&sent, id(&layer_surface)), vec![3]);
    assert_eq!(attaches(&sent, surface), 1);
}
