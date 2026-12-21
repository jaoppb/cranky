//! The backdrop of a bar through the state: created before the bar and mapped before its first
//! commit, mapped and unmapped with the bar, moved with it and destroyed with it.

use crate::adapters::wayland::bar_geometry::BarGeometry;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::tests::fixture::Fake;
use crate::adapters::wayland::tests::fixture::wire::{Request, id};
use crate::adapters::wayland::types::ConfigureGate;
use cranky_config::domain::{
    BarConfig, BarName, BarOverrides, BarRule, BarSize, BarsConfig, Config, DismissTrigger,
    MonitorPatterns, PopupEmbed, Visibility,
};
use cranky_events::signals::{BarSite, BarState, BarStatesMap};
use cranky_primitives::{DynamicValue, ModuleOptions, MonitorFocus, MonitorId};
use std::collections::HashMap;

/// `wl_surface.{destroy,attach,commit}`, `zwlr_layer_shell_v1.get_layer_surface` and
/// `zwlr_layer_surface_v1.{destroy,set_layer}`, `wp_viewport.destroy`.
const DESTROY: u16 = 0;
const ATTACH: u16 = 1;
const COMMIT: u16 = 6;
const GET_LAYER_SURFACE: u16 = 0;
const LAYER_SURFACE_DESTROY: u16 = 7;
/// `zwlr_layer_surface_v1.set_keyboard_interactivity`: its argument is the keyboard mode, `0` for
/// none.
const SET_KEYBOARD_INTERACTIVITY: u16 = 4;

fn listing(triggers: Vec<DismissTrigger>) -> BarConfig {
    BarConfig::default()
        .with_size(BarSize::Pixels(30))
        .with_dismiss(triggers)
}

/// A state with DP-1 and `bar` in its config, nothing created yet.
fn state_with(fake: &Fake, bar: BarConfig) -> WaylandState {
    let mut state = fake.state(PopupEmbed::Composite);
    state.outputs.push(fake.output_info(7, "DP-1"));
    let config = Config::default().with_bars(BarsConfig::new(vec![bar]));
    state.hub.config_tx().send(config).expect("config");
    state
}

fn create(fake: &Fake, state: &mut WaylandState) {
    state.create_bars(&fake.queue_handle).expect("bars");
}

fn position(requests: &[Request], object: u32, opcode: u16) -> usize {
    requests
        .iter()
        .position(|request| request.object == object && request.opcode == opcode)
        .unwrap_or_else(|| panic!("no request {opcode} to {object}"))
}

fn count(requests: &[Request], object: u32, opcode: u16) -> usize {
    requests
        .iter()
        .filter(|request| request.object == object && request.opcode == opcode)
        .count()
}

fn backdrop_ids(state: &WaylandState) -> (u32, u32) {
    let backdrop = state.bars[0].backdrop.as_ref().expect("a backdrop");
    (id(backdrop.surface()), id(backdrop.layer_surface()))
}

/// A bar with `click_outside` and no keyboard mode asks for no keyboard on its layer surface nor on
/// its backdrop's, so the keys stay with the focused window.
#[test]
fn a_click_outside_bar_without_a_keyboard_mode_asks_for_no_keyboard_on_either_surface() {
    let fake = Fake::new();
    let mut state = state_with(&fake, listing(vec![DismissTrigger::ClickOutside]));
    fake.requests();

    create(&fake, &mut state);

    let requests = fake.requests();
    let (_, backdrop_layer) = backdrop_ids(&state);
    let bar_layer = id(&state.bars[0].layer_surface);
    let modes: Vec<(u32, u32)> = requests
        .iter()
        .filter(|request| request.opcode == SET_KEYBOARD_INTERACTIVITY)
        .filter(|request| request.object == backdrop_layer || request.object == bar_layer)
        .map(|request| (request.object, request.arg))
        .collect();
    assert_eq!(modes.len(), 2, "one request per layer surface: {modes:?}");
    assert!(modes.contains(&(backdrop_layer, 0)), "{modes:?}");
    assert!(modes.contains(&(bar_layer, 0)), "{modes:?}");
}

/// The backdrop's layer surface is requested before the bar's, and its first commit precedes the
/// bar's, so it stacks under the bar on a compositor that stacks by creation and map order.
#[test]
fn a_shown_bar_with_click_outside_gets_its_backdrop_first() {
    let fake = Fake::new();
    let mut state = state_with(&fake, listing(vec![DismissTrigger::ClickOutside]));
    fake.requests();

    create(&fake, &mut state);

    let requests = fake.requests();
    let (backdrop_surface, backdrop_layer) = backdrop_ids(&state);
    let layer_requests: Vec<u32> = requests
        .iter()
        .filter(|request| request.opcode == GET_LAYER_SURFACE)
        .filter(|request| request.object == fake.layer_shell_id())
        .map(|request| request.arg)
        .collect();
    assert_eq!(
        layer_requests,
        [backdrop_layer, id(&state.bars[0].layer_surface)]
    );
    let first_commit = position(&requests, backdrop_surface, COMMIT);
    assert!(first_commit < position(&requests, id(&state.bars[0].surface), COMMIT));
}

/// A bar that lists `click_outside` only in a rule that does not match gets a backdrop, which
/// stays unmapped.
#[test]
fn a_backdrop_for_a_rule_that_does_not_match_stays_unmapped() {
    let fake = Fake::new();
    let overrides = BarOverrides::default().with_dismiss(vec![DismissTrigger::ClickOutside]);
    let patterns = MonitorPatterns::new(vec!["HDMI-A-1".to_string()]);
    let rule = BarRule::new(patterns, Some(MonitorFocus::Focused), overrides).expect("rule");
    let mut state = state_with(&fake, listing(Vec::new()).with_rules(vec![rule]));
    fake.requests();

    create(&fake, &mut state);

    let (backdrop_surface, _) = backdrop_ids(&state);
    assert_eq!(count(&fake.requests(), backdrop_surface, COMMIT), 0);
}

/// A bar that never lists `click_outside` still gets its backdrop, so a later config that lists it
/// has one under every bar; it is never mapped.
#[test]
fn a_bar_that_never_lists_click_outside_gets_an_unmapped_backdrop() {
    let fake = Fake::new();
    let mut state = state_with(&fake, listing(vec![DismissTrigger::Escape]));
    fake.requests();

    create(&fake, &mut state);

    let (backdrop_surface, _) = backdrop_ids(&state);
    assert_eq!(count(&fake.requests(), backdrop_surface, COMMIT), 0);
    assert!(!state.bars[0].backdrop.as_ref().unwrap().is_mapped());
}

/// Without `wp_viewporter` a bar that never lists `click_outside` opens without a backdrop and
/// says nothing.
#[test]
fn without_wp_viewporter_a_bar_that_never_lists_click_outside_opens_quietly() {
    let fake = Fake::new();
    let mut state = state_with(&fake, listing(vec![DismissTrigger::Escape]));
    state.outputs.viewporter = None;

    let logs = cranky_test_utils::capture_logs(|| create(&fake, &mut state));

    assert!(state.bars[0].backdrop.is_none());
    assert!(!logs.contains("wp_viewporter"), "{logs}");
}

/// Without `wp_viewporter` the bar opens without a backdrop and the missing global is reported
/// once for the bar.
#[test]
fn without_wp_viewporter_the_bar_has_no_backdrop_and_a_warning_names_the_global() {
    let fake = Fake::new();
    let mut state = state_with(&fake, listing(vec![DismissTrigger::ClickOutside]));
    state.outputs.viewporter = None;

    let logs = cranky_test_utils::capture_logs(|| create(&fake, &mut state));

    assert!(state.bars[0].backdrop.is_none());
    assert_eq!(logs.matches("needs wp_viewporter").count(), 1, "{logs}");
    assert!(logs.contains("click_outside"), "{logs}");
}

fn states(visibility: Visibility) -> BarStatesMap {
    let site = BarSite::new(BarName::main(), MonitorId::new("DP-1"));
    BarStatesMap::from([(site, BarState::new(visibility))])
}

/// A created, configured bar with an unmapped backdrop, hidden or shown.
fn with_backdrop_bar(fake: &Fake, bar: &BarConfig, visibility: Visibility) -> WaylandState {
    let mut state = state_with(fake, bar.clone());
    let mut open = fake.bar("DP-1", 1);
    open.geometry = BarGeometry::from_bar(bar, 5);
    open.visibility = visibility;
    open.backdrop = Some(fake.backdrop());
    state.bars.push(open);
    state
}

/// Showing a bar asks for its backdrop's map before the bar's own commit.
#[test]
fn showing_a_bar_maps_its_backdrop_before_the_bar_commits() {
    let fake = Fake::new();
    let bar = listing(vec![DismissTrigger::ClickOutside]);
    let mut state = with_backdrop_bar(&fake, &bar, Visibility::Hidden);
    state.bars[0].configure = ConfigureGate::Configured;
    let (backdrop_surface, _) = backdrop_ids(&state);
    fake.requests();

    state.apply_bar_states(&states(Visibility::Shown), &fake.queue_handle);

    let requests = fake.requests();
    let bar_surface = id(&state.bars[0].surface);
    assert!(
        position(&requests, backdrop_surface, COMMIT) < position(&requests, bar_surface, COMMIT)
    );
}

/// A bar whose backdrop its `dismiss` no longer lists is shown without mapping it.
#[test]
fn showing_a_bar_that_stopped_listing_click_outside_leaves_its_backdrop_unmapped() {
    let fake = Fake::new();
    let mut state = with_backdrop_bar(&fake, &listing(Vec::new()), Visibility::Hidden);
    let (backdrop_surface, _) = backdrop_ids(&state);
    fake.requests();

    state.apply_bar_states(&states(Visibility::Shown), &fake.queue_handle);

    assert_eq!(count(&fake.requests(), backdrop_surface, COMMIT), 0);
}

fn slide() -> ModuleOptions {
    ModuleOptions::new(HashMap::from([
        ("kind".to_string(), DynamicValue::String("slide".into())),
        ("duration_ms".to_string(), DynamicValue::Number(200.0)),
        ("easing".to_string(), DynamicValue::String("linear".into())),
    ]))
}

/// Hiding takes the backdrop off the screen at once, before the bar's slide asks for anything.
#[test]
fn hiding_a_sliding_bar_unmaps_its_backdrop_before_the_slide_starts() {
    let fake = Fake::new();
    let bar = listing(vec![DismissTrigger::ClickOutside]).with_animation(slide());
    let mut state = with_backdrop_bar(&fake, &bar, Visibility::Shown);
    state.bars[0].backdrop.as_mut().unwrap().request_map();
    let (backdrop_surface, _) = backdrop_ids(&state);
    fake.requests();

    state.apply_bar_states(&states(Visibility::Hidden), &fake.queue_handle);

    let requests = fake.requests();
    let attach = position(&requests, backdrop_surface, ATTACH);
    assert_eq!(requests[attach].arg, 0, "a null buffer");
    let layer_surface = id(&state.bars[0].layer_surface);
    let first_of_slide = requests
        .iter()
        .position(|request| request.object == layer_surface)
        .expect("the slide asks the compositor for something");
    assert!(attach < first_of_slide);
}

/// Destroying a bar destroys what its backdrop made, and forgets a pointer on it.
#[test]
fn destroying_a_bar_destroys_its_backdrop_and_forgets_the_pointer_on_it() {
    let fake = Fake::new();
    let mut state = with_backdrop_bar(
        &fake,
        &listing(vec![DismissTrigger::ClickOutside]),
        Visibility::Shown,
    );
    let (surface, layer_surface) = backdrop_ids(&state);
    state.pointer_surface = Some(state.bars[0].backdrop.as_ref().unwrap().surface().clone());
    fake.requests();

    state.destroy_bars_on("DP-1");

    let requests = fake.requests();
    assert_eq!(count(&requests, layer_surface, LAYER_SURFACE_DESTROY), 1);
    assert_eq!(count(&requests, surface, DESTROY), 1);
    assert!(state.pointer_surface.is_none());
}

/// A configure that crosses the unmapping of a hidden bar on the wire is not acknowledged: the
/// compositor discarded it, and acknowledging it is a protocol error. A shown bar still answers.
#[test]
fn a_configure_of_a_hidden_bar_is_not_acknowledged_but_a_shown_one_is() {
    use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::Event;
    const ACK_CONFIGURE: u16 = 6;
    let fake = Fake::new();
    let mut state = with_backdrop_bar(&fake, &listing(Vec::new()), Visibility::Hidden);
    let layer_surface = id(&state.bars[0].layer_surface);
    let proxy = state.bars[0].layer_surface.clone();
    let event = || Event::Configure {
        serial: 9,
        width: 1280,
        height: 30,
    };
    fake.requests();

    cranky_test_utils::block_on(async {
        fake.deliver(&mut state, (&proxy, event()));
        assert_eq!(count(&fake.requests(), layer_surface, ACK_CONFIGURE), 0);

        state.bars[0].visibility = Visibility::Shown;
        fake.deliver(&mut state, (&proxy, event()));
        assert_eq!(count(&fake.requests(), layer_surface, ACK_CONFIGURE), 1);
    });
}
