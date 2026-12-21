//! `click_other_bar`: a press on one bar of an output dismisses the other bars of that output that
//! list it, after the press's click has been sent and the app had time to run the click's action.

use crate::adapters::wayland::dispatch_pointer::handle_pointer_button;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::tests::fixture::pointer::{LEFT, PRESSED, RELEASED, popup};
use crate::adapters::wayland::tests::fixture::{Fake, popup_kind};
use cranky_config::domain::{BarConfig, BarName, BarsConfig, Config, DismissTrigger, Visibility};
use cranky_events::signals::BarSite;
use cranky_primitives::MonitorId;
use cranky_render::vdom::domain::UiCommand;
use std::time::Duration;
use tokio::sync::mpsc::{Receiver, channel};
use wayland_client::protocol::wl_surface::WlSurface;

fn top() -> BarName {
    BarName::new("top").expect("valid name")
}

/// The drawer, `main` on DP-1 with a popup open and `dismiss`, and the bar `top` on DP-1 beside it.
fn drawer_and_top(
    fake: &Fake,
    dismiss: Vec<DismissTrigger>,
) -> (WaylandState, Receiver<UiCommand>) {
    let (mut state, _popup) = popup(fake, 1);
    state.bars.push(fake.bar_of((top(), "DP-1"), 1));
    let drawer = BarConfig::named(BarName::main()).with_dismiss(dismiss);
    let bars = BarsConfig::new(vec![drawer, BarConfig::named(top())]);
    let config = Config::default().with_bars(bars);
    state.hub.config_tx().send(config).expect("config");
    let (ui_tx, ui_rx) = channel(4);
    state.ui_tx = Some(ui_tx);
    (state, ui_rx)
}

fn click_on(state: &mut WaylandState, surface: &WlSurface) {
    state.pointer_surface = Some(surface.clone());
    handle_pointer_button(state, LEFT, PRESSED);
    handle_pointer_button(state, LEFT, RELEASED);
}

fn hide_of_main() -> UiCommand {
    UiCommand::HideBar(BarSite::new(BarName::main(), MonitorId::new("DP-1")))
}

/// What reaches the app within a moment longer than the settle time.
async fn hides(ui_rx: &mut Receiver<UiCommand>) -> Vec<UiCommand> {
    tokio::time::sleep(Duration::from_millis(250)).await;
    std::iter::from_fn(|| ui_rx.try_recv().ok()).collect()
}

/// The popups of the drawer close first, as for any dismissal; with none open the hide is asked
/// for, not at once but after the click, so a toggle of the drawer that the click ran is not undone.
#[test]
fn a_click_on_another_bar_closes_the_popups_first_and_then_asks_to_hide_after_a_settle() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer_and_top(&fake, vec![DismissTrigger::ClickOtherBar]);
        let top_surface = state.bars[1].surface.clone();

        click_on(&mut state, &top_surface);
        assert!(!state.floating_surfaces.contains_key(&popup_kind()));
        assert_eq!(hides(&mut ui_rx).await, Vec::<UiCommand>::new());

        click_on(&mut state, &top_surface);
        assert_eq!(ui_rx.try_recv().ok(), None, "not before the settle time");
        assert_eq!(hides(&mut ui_rx).await, [hide_of_main()]);
    });
}

/// The press alone changes nothing: the dismissal waits for its click.
#[test]
fn a_press_without_its_release_dismisses_nothing() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer_and_top(&fake, vec![DismissTrigger::ClickOtherBar]);
        state.floating_surfaces.clear();
        state.pointer_surface = Some(state.bars[1].surface.clone());

        handle_pointer_button(&mut state, LEFT, PRESSED);

        assert_eq!(hides(&mut ui_rx).await, Vec::<UiCommand>::new());
    });
}

/// A bar that lists only `click_outside` stays open when another bar is pressed.
#[test]
fn a_bar_that_lists_only_click_outside_stays_open() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer_and_top(&fake, vec![DismissTrigger::ClickOutside]);
        state.floating_surfaces.clear();
        let top_surface = state.bars[1].surface.clone();

        click_on(&mut state, &top_surface);

        assert_eq!(hides(&mut ui_rx).await, Vec::<UiCommand>::new());
    });
}

/// A press on the bar itself, or on a popup of it, is not a press on another bar.
#[test]
fn a_press_on_the_bar_itself_or_its_own_popup_does_not_dismiss_it() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer_and_top(&fake, vec![DismissTrigger::ClickOtherBar]);
        let own_popup = state.floating_surfaces[&popup_kind()].surface.clone();
        let own_surface = state.bars[0].surface.clone();

        click_on(&mut state, &own_surface);
        click_on(&mut state, &own_popup);

        assert_eq!(hides(&mut ui_rx).await, Vec::<UiCommand>::new());
    });
}

/// A bar on another output is not pressed by a press on this one.
#[test]
fn a_press_on_a_bar_of_another_output_does_not_dismiss() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer_and_top(&fake, vec![DismissTrigger::ClickOtherBar]);
        state.floating_surfaces.clear();
        state.bars[1].output_name = "HDMI-A-1".to_string();
        let top_surface = state.bars[1].surface.clone();

        click_on(&mut state, &top_surface);

        assert_eq!(hides(&mut ui_rx).await, Vec::<UiCommand>::new());
    });
}

/// A hidden bar has nothing to dismiss.
#[test]
fn a_hidden_bar_is_not_asked_to_hide() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer_and_top(&fake, vec![DismissTrigger::ClickOtherBar]);
        state.floating_surfaces.clear();
        state.bars[0].visibility = Visibility::Hidden;
        let top_surface = state.bars[1].surface.clone();

        click_on(&mut state, &top_surface);

        assert_eq!(hides(&mut ui_rx).await, Vec::<UiCommand>::new());
    });
}

/// A press on a popup of another bar counts as a press on that bar.
#[test]
fn a_press_on_a_popup_of_another_bar_dismisses_too() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer_and_top(&fake, vec![DismissTrigger::ClickOtherBar]);
        // The fixture's popup belongs to `main`; make `main` the pressed bar and `top` the drawer.
        let drawer = BarConfig::named(top()).with_dismiss(vec![DismissTrigger::ClickOtherBar]);
        let config = Config::default().with_bars(BarsConfig::new(vec![
            BarConfig::named(BarName::main()),
            drawer,
        ]));
        state.hub.config_tx().send(config).expect("config");
        let popup_surface = state.floating_surfaces[&popup_kind()].surface.clone();

        click_on(&mut state, &popup_surface);

        let site = BarSite::new(top(), MonitorId::new("DP-1"));
        assert_eq!(hides(&mut ui_rx).await, [UiCommand::HideBar(site)]);
    });
}

/// The next press forgets what an earlier one noted: a press on no bar of ours dismisses nothing,
/// and a release without a press of ours dismisses nothing.
#[test]
fn a_press_on_no_bar_of_ours_notes_nothing() {
    cranky_test_utils::block_on(async {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer_and_top(&fake, vec![DismissTrigger::ClickOtherBar]);
        state.floating_surfaces.clear();
        let top_surface = state.bars[1].surface.clone();
        state.pointer_surface = Some(top_surface);
        handle_pointer_button(&mut state, LEFT, PRESSED);
        let foreign = fake.surface();
        state.pointer_surface = Some(foreign);
        handle_pointer_button(&mut state, LEFT, PRESSED);
        handle_pointer_button(&mut state, LEFT, RELEASED);

        assert_eq!(hides(&mut ui_rx).await, Vec::<UiCommand>::new());
    });
}
