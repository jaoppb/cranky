//! Hiding and showing bars: what the surface, the popups and the frames of a bar do when the bar
//! states change, and which state a new bar starts in.

use crate::adapters::wayland::command::SurfaceCommand;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::surface_handler::handle_cmd;
use crate::adapters::wayland::tests::fixture::pointer::drain;
use crate::adapters::wayland::tests::fixture::wire::{Request, id};
use crate::adapters::wayland::tests::fixture::{Fake, solid};
use crate::adapters::wayland::types::{ConfigureGate, Resume};
use cranky_config::domain::{BarConfig, BarsConfig, Config, Paint, Visibility};
use cranky_events::core::{InteractionEvent, SurfaceLifecycleEvent};
use cranky_events::signals::{BarSite, BarState, BarStatesMap};
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer};
use cranky_primitives::{BarName, ModuleId, MonitorId};
use cranky_render::layout_engine::domain::{FloatingKind, PopupTarget};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::Event;

/// `wl_surface.{attach,commit}`.
const ATTACH: u16 = 1;
const COMMIT: u16 = 6;
/// `zwlr_layer_surface_v1.ack_configure`.
const ACK_CONFIGURE: u16 = 6;

fn side() -> BarName {
    BarName::new("side").expect("a valid bar name")
}

fn site(bar: &BarName) -> BarSite {
    BarSite::new(bar.clone(), MonitorId::new("DP-1"))
}

fn states(entries: &[(&BarName, Visibility)]) -> BarStatesMap {
    entries
        .iter()
        .map(|(bar, visibility)| (site(bar), BarState::new(*visibility)))
        .collect()
}

/// A state with the shown bars `main` and `side` on DP-1.
fn with_two_bars(fake: &Fake) -> WaylandState {
    let mut state = fake.state(Paint::Composite);
    state.bars.push(fake.bar_of((BarName::main(), "DP-1"), 1));
    state.bars.push(fake.bar_of((side(), "DP-1"), 1));
    state
}

fn frame_of(bar: &BarName, module: u32) -> SurfaceCommand {
    let frame = ModuleFrame::new(
        ModuleId::new(module),
        MonitorId::new("DP-1"),
        PlacedBuffer::new(Position::new(0, 0), solid(3, 2, [1; 4])),
    );
    SurfaceCommand::new(frame.with_bar(bar.clone()), None)
}

fn sent_to(requests: &[Request], surface: u32, opcode: u16) -> usize {
    requests
        .iter()
        .filter(|request| request.object == surface && request.opcode == opcode)
        .count()
}

/// Hiding unmaps the bar with an empty commit and leaves the other bar alone.
#[test]
fn hiding_a_bar_unmaps_only_that_bar() {
    let fake = Fake::new();
    let mut state = with_two_bars(&fake);
    let (main_surface, side_surface) = (id(&state.bars[0].surface), id(&state.bars[1].surface));
    fake.requests();

    state.apply_bar_states(
        &states(&[(&side(), Visibility::Hidden)]),
        &fake.queue_handle,
    );

    let requests = fake.requests();
    assert_eq!(state.bars[1].visibility, Visibility::Hidden);
    assert_eq!(state.bars[0].visibility, Visibility::Shown);
    let attach = requests
        .iter()
        .find(|request| request.object == side_surface && request.opcode == ATTACH)
        .expect("an attach to the hidden bar");
    assert_eq!(attach.arg, 0, "a null buffer unmaps the surface");
    assert_eq!(sent_to(&requests, side_surface, COMMIT), 1);
    assert_eq!(sent_to(&requests, main_surface, ATTACH), 0);
    assert_eq!(sent_to(&requests, main_surface, COMMIT), 0);
}

/// Asking again for the state a bar is in does nothing.
#[test]
fn a_state_the_bar_is_already_in_sends_nothing() {
    let fake = Fake::new();
    let mut state = with_two_bars(&fake);
    state.apply_bar_states(
        &states(&[(&side(), Visibility::Hidden)]),
        &fake.queue_handle,
    );
    fake.requests();

    state.apply_bar_states(
        &states(&[(&side(), Visibility::Hidden)]),
        &fake.queue_handle,
    );
    state.apply_bar_states(
        &states(&[(&BarName::main(), Visibility::Shown)]),
        &fake.queue_handle,
    );

    assert_eq!(fake.requests().len(), 0);
}

/// What the module `module` is sent when its popup on DP-1 closes under it.
fn popup_dismissed(module: u32) -> (ModuleId, MonitorId, InteractionEvent) {
    let event = InteractionEvent::Lifecycle(SurfaceLifecycleEvent::PopupDismissed);
    (ModuleId::new(module), MonitorId::new("DP-1"), event)
}

/// The popup of `module` on DP-1 that sits on `bar`.
fn popup_of(bar: &BarName, module: u32) -> FloatingKind {
    let target = PopupTarget::new(ModuleId::new(module), MonitorId::new("DP-1"));
    FloatingKind::Popup(target.with_bar(bar.clone()))
}

/// Hiding closes the popups the bar owns, tells their owners, and keeps those of other bars.
#[test]
fn hiding_a_bar_closes_its_popups_and_keeps_the_others() {
    let fake = Fake::new();
    let mut state = with_two_bars(&fake);
    for (bar, module) in [(side(), 5), (BarName::main(), 6)] {
        let floating = fake.floating(Size::new(2, 2), solid(2, 2, [0; 4]));
        state
            .floating_surfaces
            .insert(popup_of(&bar, module), floating);
    }

    let mut rx = state.hub.pointer_router().tap();
    state.apply_bar_states(
        &states(&[(&side(), Visibility::Hidden)]),
        &fake.queue_handle,
    );

    assert!(!state.floating_surfaces.contains_key(&popup_of(&side(), 5)));
    assert_eq!(drain(&mut rx), vec![popup_dismissed(5)]);
    assert!(
        state
            .floating_surfaces
            .contains_key(&popup_of(&BarName::main(), 6))
    );
}

/// A hidden bar takes no frame: the newest one of each module is held, not attached.
#[test]
fn a_hidden_bar_holds_the_newest_frame_of_each_module_instead_of_attaching_it() {
    let fake = Fake::new();
    let mut state = with_two_bars(&fake);
    state.apply_bar_states(
        &states(&[(&side(), Visibility::Hidden)]),
        &fake.queue_handle,
    );
    let surface = id(&state.bars[1].surface);
    fake.requests();

    handle_cmd(&mut state, &fake.queue_handle, &frame_of(&side(), 2)).expect("held");
    handle_cmd(&mut state, &fake.queue_handle, &frame_of(&side(), 2)).expect("held");
    handle_cmd(&mut state, &fake.queue_handle, &frame_of(&side(), 3)).expect("held");

    assert_eq!(state.bars[1].held.len(), 2);
    assert_eq!(sent_to(&fake.requests(), surface, ATTACH), 0);
    assert_eq!(
        state.bars[1].shm_buffer.width(),
        1,
        "no buffer was made for it"
    );
}

/// A state with `main` hidden after it was painted once, and what it held while hidden shown
/// again but not yet configured.
fn shown_again_awaiting_configure(fake: &Fake) -> (WaylandState, u32) {
    let mut state = fake.state(Paint::Composite);
    let mut bar = fake.bar_of((BarName::main(), "DP-1"), 1);
    (bar.width, bar.height) = (3, 2);
    state.bars.push(bar);
    let surface = id(&state.bars[0].surface);
    let main = BarName::main();
    handle_cmd(&mut state, &fake.queue_handle, &frame_of(&main, 2)).expect("painted");
    state.apply_bar_states(&states(&[(&main, Visibility::Hidden)]), &fake.queue_handle);
    handle_cmd(&mut state, &fake.queue_handle, &frame_of(&main, 2)).expect("held");
    state.apply_bar_states(&states(&[(&main, Visibility::Shown)]), &fake.queue_handle);
    (state, surface)
}

/// Showing waits for the compositor's configure, which attaches what the modules painted while
/// the bar was hidden.
#[test]
fn showing_a_bar_attaches_nothing_before_its_configure() {
    let fake = Fake::new();
    let (mut state, surface) = shown_again_awaiting_configure(&fake);
    let requests = fake.requests();

    assert_eq!(state.bars[0].visibility, Visibility::Shown);
    assert_eq!(state.bars[0].configure, ConfigureGate::Pending);
    assert_eq!(
        sent_to(&requests, surface, ATTACH),
        2,
        "only the painted frame and the unmapping attach"
    );
    handle_cmd(
        &mut state,
        &fake.queue_handle,
        &frame_of(&BarName::main(), 3),
    )
    .expect("held");
    assert_eq!(
        state.bars[0].held.len(),
        2,
        "a frame before the configure is held too"
    );
    assert_eq!(sent_to(&fake.requests(), surface, ATTACH), 0);
}

/// Once configured, the bar shows the frame from before the hide and then the held ones.
#[test]
fn a_configured_bar_attaches_the_held_frames_after_the_old_one() {
    let fake = Fake::new();
    let (mut state, surface) = shown_again_awaiting_configure(&fake);
    handle_cmd(
        &mut state,
        &fake.queue_handle,
        &frame_of(&BarName::main(), 3),
    )
    .expect("held");
    fake.requests();

    fake.configure_bar(&mut state, Size::new(0, 0));

    assert_eq!(state.bars[0].configure, ConfigureGate::Configured);
    assert!(state.bars[0].held.is_empty());
    assert_eq!(sent_to(&fake.requests(), surface, ATTACH), 3);
    assert_eq!(state.bars[0].shm_buffer.width(), 3);
    assert_eq!(state.bars[0].resume, Resume::Nothing);
}

/// Nothing repaints a bar whose modules did not change while it was hidden, so the frame it
/// showed before is put back when it is configured again.
#[test]
fn showing_a_bar_puts_back_the_frame_it_showed_before_it_was_hidden() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Composite);
    let mut bar = fake.bar_of((BarName::main(), "DP-1"), 1);
    (bar.width, bar.height) = (3, 2);
    state.bars.push(bar);
    let surface = id(&state.bars[0].surface);
    handle_cmd(
        &mut state,
        &fake.queue_handle,
        &frame_of(&BarName::main(), 2),
    )
    .expect("painted");
    state.apply_bar_states(
        &states(&[(&BarName::main(), Visibility::Hidden)]),
        &fake.queue_handle,
    );
    state.apply_bar_states(
        &states(&[(&BarName::main(), Visibility::Shown)]),
        &fake.queue_handle,
    );
    fake.requests();

    fake.configure_bar(&mut state, Size::new(0, 0));

    let requests = fake.requests();
    assert_eq!(sent_to(&requests, surface, ATTACH), 1);
    assert_eq!(sent_to(&requests, surface, COMMIT), 1);
}

/// A bar that was never hidden puts nothing back when it is first configured.
#[test]
fn a_bar_that_was_never_hidden_attaches_nothing_when_configured() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Composite);
    let mut bar = fake.bar_of((BarName::main(), "DP-1"), 1);
    bar.configure = ConfigureGate::Pending;
    let surface = id(&bar.surface);
    state.bars.push(bar);
    fake.requests();

    fake.configure_bar(&mut state, Size::new(0, 0));

    assert_eq!(sent_to(&fake.requests(), surface, ATTACH), 0);
}

fn config_with(bar: BarConfig) -> Config {
    Config::default().with_bars(BarsConfig::new(vec![bar]))
}

/// A new bar starts as its config says, and hidden stays unmapped through its first configure.
#[test]
fn a_bar_configured_hidden_is_created_hidden_and_stays_unmapped() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Composite);
    let hidden = BarConfig::named(side()).with_visible(Visibility::Hidden);
    state
        .hub
        .config_tx()
        .send(config_with(hidden))
        .expect("config");
    state.outputs.push(fake.output_info(7, "DP-1"));

    state.create_bars(&fake.queue_handle).expect("created");
    handle_cmd(&mut state, &fake.queue_handle, &frame_of(&side(), 2)).expect("held");

    assert_eq!(state.bars[0].visibility, Visibility::Hidden);
    assert_eq!(state.bars[0].held.len(), 1);
}

/// The published state wins over the config when a bar is created, which is how a reload keeps
/// what a command did; with no entry the config decides.
#[test]
fn a_new_bar_takes_the_published_state_over_its_config() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Composite);
    let hidden = BarConfig::named(side()).with_visible(Visibility::Hidden);
    state
        .hub
        .config_tx()
        .send(config_with(hidden))
        .expect("config");
    state.outputs.push(fake.output_info(7, "DP-1"));
    state
        .hub
        .bars_tx()
        .send(states(&[(&side(), Visibility::Shown)]))
        .expect("states");

    state.create_bars(&fake.queue_handle).expect("created");

    assert_eq!(state.bars[0].visibility, Visibility::Shown);
}

/// Delivers the compositor's configure to the first bar and returns what that sent. The size is
/// left to the client, so no resize follows.
fn configured(fake: &Fake, state: &mut WaylandState) -> Vec<Request> {
    fake.requests();
    fake.configure_bar(state, Size::new(0, 0));
    fake.requests()
}

/// A bar that starts hidden gets one configure, for the commit that created it. It is answered and
/// kept, and the show uses it: the compositor may send no other.
#[test]
fn a_bar_that_started_hidden_shows_on_the_configure_it_got_while_hidden() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        let mut bar = fake.bar_of((BarName::main(), "DP-1"), 1);
        (bar.visibility, bar.configure) = (Visibility::Hidden, ConfigureGate::Pending);
        (bar.width, bar.height) = (3, 2);
        let (surface, layer_surface) = (id(&bar.surface), id(&bar.layer_surface));
        state.bars.push(bar);
        handle_cmd(
            &mut state,
            &fake.queue_handle,
            &frame_of(&BarName::main(), 2),
        )
        .expect("held");

        let sent = configured(&fake, &mut state);
        assert_eq!(sent_to(&sent, layer_surface, ACK_CONFIGURE), 1);
        assert_eq!(sent_to(&sent, surface, ATTACH), 0);

        let main = BarName::main();
        state.apply_bar_states(&states(&[(&main, Visibility::Shown)]), &fake.queue_handle);

        assert!(sent_to(&fake.requests(), surface, ATTACH) > 0);
        assert!(state.bars[0].held.is_empty());
        assert_eq!(state.bars[0].configure, ConfigureGate::Configured);
    });
}

/// A hide that overtakes the configure of a show leaves nothing on the bar when the configure
/// arrives, and the next show needs no other.
#[test]
fn a_hide_that_overtakes_a_show_attaches_nothing_to_the_hidden_bar() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let mut state = fake.state(Paint::Composite);
        state.bars.push(fake.bar_of((BarName::main(), "DP-1"), 1));
        let (surface, layer_surface) =
            (id(&state.bars[0].surface), id(&state.bars[0].layer_surface));
        let main = BarName::main();
        for visibility in [Visibility::Hidden, Visibility::Shown, Visibility::Hidden] {
            state.apply_bar_states(&states(&[(&main, visibility)]), &fake.queue_handle);
        }

        let sent = configured(&fake, &mut state);
        assert_eq!(sent_to(&sent, layer_surface, ACK_CONFIGURE), 1);
        assert_eq!(sent_to(&sent, surface, ATTACH), 0);

        state.apply_bar_states(&states(&[(&main, Visibility::Shown)]), &fake.queue_handle);

        assert_eq!(sent_to(&fake.requests(), surface, ATTACH), 1);
    });
}

/// The same for the click-outside backdrop: a configure that arrives after it was unmapped again is
/// kept, and the next map request attaches at once.
#[test]
fn a_backdrop_maps_on_the_configure_it_got_while_unmapped() {
    let fake = Fake::new();
    let mut state = fake.state(Paint::Composite);
    state.bars.push(fake.bar_of((BarName::main(), "DP-1"), 1));
    let mut backdrop = fake.backdrop();
    backdrop.request_map();
    let (surface, proxy) = (id(backdrop.surface()), backdrop.layer_surface().clone());
    state.bars[0].backdrop = Some(backdrop);
    state.unmap_backdrop(0);
    fake.requests();

    let event = Event::Configure {
        serial: 4,
        width: 1280,
        height: 720,
    };
    fake.deliver(&mut state, (&proxy, event));
    let sent = fake.requests();
    assert_eq!(sent_to(&sent, id(&proxy), ACK_CONFIGURE), 1);
    assert_eq!(sent_to(&sent, surface, ATTACH), 0);

    let backdrop = state.bars[0].backdrop.as_mut().expect("a backdrop");
    backdrop.request_map();

    assert_eq!(sent_to(&fake.requests(), surface, ATTACH), 1);
}
