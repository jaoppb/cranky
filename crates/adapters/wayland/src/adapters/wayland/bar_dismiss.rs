//! Dismissing a bar by a key or by a press outside it: which bar a trigger belongs to, what
//! closes before the bar does, and the request that hides it. `dismiss_bar` and `DismissOutcome`
//! are the seam any other trigger goes through.

use super::bar_teardown::is_owned_by;
use super::floating_lifecycle::{TeardownCause, teardown_floating};
use super::state::WaylandState;
use cranky_config::domain::{DismissTrigger, Visibility};
use cranky_events::signals::BarSite;
use cranky_primitives::MonitorId;
use cranky_render::layout_engine::domain::FloatingKind;
use cranky_render::vdom::domain::{UiCommand, UiCommandSender};
use tracing::debug;
use wayland_client::protocol::wl_surface::WlSurface;

/// What Escape does when it reaches `focus`, a surface of a bar or of one of its popups: closes the
/// popups that bar has open, and when it has none, asks the app to hide the bar if its `dismiss`
/// lists `escape`. Returns whether it did either.
pub(super) fn dismiss_bar_of(state: &mut WaylandState, focus: &WlSurface) -> bool {
    let Some(index) = owning_bar(state, focus) else {
        return false;
    };
    dismiss_bar(state, index, DismissTrigger::Escape) != DismissOutcome::Ignored
}

/// What a dismissal trigger did to a bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DismissOutcome {
    /// Nothing: the bar is hidden, does not list the trigger, or there is no channel to the app.
    Ignored,
    /// The bar's popups were closed; the bar stays.
    ClosedPopups,
    /// The app was asked to hide the bar.
    RequestedHide,
}

/// Runs `trigger` on the bar at `index`: its open popups close first; with none open the app is
/// asked to hide it, when it is shown and its `dismiss` lists `trigger`.
pub(super) fn dismiss_bar(
    state: &mut WaylandState,
    index: usize,
    trigger: DismissTrigger,
) -> DismissOutcome {
    if close_popups_of(state, index) {
        DismissOutcome::ClosedPopups
    } else if request_hide(state, index, trigger) {
        DismissOutcome::RequestedHide
    } else {
        DismissOutcome::Ignored
    }
}

/// What a press on the backdrop of the bar at `index` does. A bar that no longer lists
/// `click_outside` (a rule changed it while it was shown) only loses its backdrop; the popups
/// stay.
pub(super) fn press_outside(state: &mut WaylandState, index: usize) -> DismissOutcome {
    let Some(bar) = state.bars.get(index) else {
        return DismissOutcome::Ignored;
    };
    let site = BarSite::new(bar.bar_name.clone(), MonitorId::new(&bar.output_name));
    if !state.dismisses_on(&site, DismissTrigger::ClickOutside) {
        state.unmap_backdrop(index);
        return DismissOutcome::Ignored;
    }
    dismiss_bar(state, index, DismissTrigger::ClickOutside)
}

/// The index of the bar `focus` belongs to: its own surface, or a popup or panel it owns.
pub(super) fn owning_bar(state: &WaylandState, focus: &WlSurface) -> Option<usize> {
    if let Some(index) = state.bars.iter().position(|bar| &bar.surface == focus) {
        return Some(index);
    }
    let (kind, _) = state
        .floating_surfaces
        .iter()
        .find(|(_, floating)| &floating.surface == focus)?;
    state.bars.iter().position(|bar| is_owned_by(kind, bar))
}

/// Closes the popups of the bar at `index` that sit directly on it (their nested popups go with
/// them). Returns whether there were any.
pub(super) fn close_popups_of(state: &mut WaylandState, index: usize) -> bool {
    let Some(bar) = state.bars.get(index) else {
        return false;
    };
    let open: Vec<FloatingKind> = state
        .floating_surfaces
        .iter()
        .filter(|(kind, floating)| {
            matches!(kind, FloatingKind::Popup(_))
                && floating.parent.is_none()
                && is_owned_by(kind, bar)
        })
        .map(|(kind, _)| kind.clone())
        .collect();
    for kind in &open {
        teardown_floating(state, kind, TeardownCause::External);
    }
    !open.is_empty()
}

/// Asks the app to hide the bar at `index`, when it is shown and lists `trigger` in its `dismiss`.
/// Returns whether it asked.
fn request_hide(state: &WaylandState, index: usize, trigger: DismissTrigger) -> bool {
    let (Some(bar), Some(ui_tx)) = (state.bars.get(index), state.ui_tx.as_ref()) else {
        return false;
    };
    let site = BarSite::new(bar.bar_name.clone(), MonitorId::new(&bar.output_name));
    if bar.visibility != Visibility::Shown || !state.dismisses_on(&site, trigger) {
        return false;
    }
    log_hide_requested(&site, trigger);
    ui_tx.send_ui_command(UiCommand::HideBar(site));
    true
}

/// Logs that `trigger` asked for the bar at `site` to be hidden.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_hide_requested(site: &BarSite, trigger: DismissTrigger) {
    debug!(
        "{trigger:?} dismisses bar {} on output {}",
        site.bar().as_str(),
        site.output().as_str()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::wayland::dispatch_pointer::{
        handle_pointer_axis, handle_pointer_button, handle_pointer_motion,
    };
    use crate::adapters::wayland::dispatch_seat::handle_key;
    use crate::adapters::wayland::keyboard::KeyboardInput;
    use crate::adapters::wayland::tests::fixture::pointer::{LEFT, PRESSED, RELEASED, popup};
    use crate::adapters::wayland::tests::fixture::wire::id;
    use crate::adapters::wayland::tests::fixture::{Fake, popup_kind};
    use cranky_config::domain::{BarConfig, BarsConfig, Config, DismissTrigger, KeyboardMode};
    use cranky_primitives::BarName;
    use tokio::sync::mpsc::{Receiver, channel};
    use wayland_client::WEnum;
    use wayland_client::protocol::wl_pointer;

    const ESC: u32 = 1;
    /// `wl_surface.commit`.
    const COMMIT: u16 = 6;

    /// The main bar on DP-1 with `dismiss`, a popup of it open, keyboard focus on the bar's own
    /// surface, and the channel a hide request would travel on.
    fn drawer(fake: &Fake, dismiss: Vec<DismissTrigger>) -> (WaylandState, Receiver<UiCommand>) {
        let (mut state, _popup_surface) = popup(fake, 1);
        let bar = BarConfig::named(BarName::main())
            .with_keyboard(KeyboardMode::Exclusive)
            .with_dismiss(dismiss);
        state
            .hub
            .config_tx()
            .send(Config::default().with_bars(BarsConfig::new(vec![bar])))
            .expect("config");
        let (ui_tx, ui_rx) = channel(4);
        state.ui_tx = Some(ui_tx);
        state.keyboard = KeyboardInput::with_escape_code(ESC);
        state.keyboard.set_focus(state.bars[0].surface.clone());
        (state, ui_rx)
    }

    fn requested(ui_rx: &mut Receiver<UiCommand>) -> Vec<UiCommand> {
        std::iter::from_fn(|| ui_rx.try_recv().ok()).collect()
    }

    fn hide_of_main() -> UiCommand {
        UiCommand::HideBar(BarSite::new(BarName::main(), MonitorId::new("DP-1")))
    }

    #[test]
    fn escape_closes_the_popup_of_the_bar_first_and_the_next_one_hides_the_bar() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer(&fake, vec![DismissTrigger::Escape]);

        assert!(handle_key(&mut state, ESC));
        assert!(!state.floating_surfaces.contains_key(&popup_kind()));
        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());

        assert!(handle_key(&mut state, ESC));
        assert_eq!(requested(&mut ui_rx), [hide_of_main()]);
    }

    #[test]
    fn escape_on_a_popup_of_the_bar_closes_it_and_the_next_one_hides_the_bar() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer(&fake, vec![DismissTrigger::Escape]);
        let surface = state.floating_surfaces[&popup_kind()].surface.clone();
        state.keyboard.set_focus(surface);

        assert!(handle_key(&mut state, ESC));
        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());

        state.keyboard.set_focus(state.bars[0].surface.clone());
        assert!(handle_key(&mut state, ESC));
        assert_eq!(requested(&mut ui_rx), [hide_of_main()]);
    }

    #[test]
    fn escape_does_not_hide_a_bar_that_does_not_list_it() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer(&fake, Vec::new());
        state.floating_surfaces.clear();

        assert!(!handle_key(&mut state, ESC));
        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());
    }

    #[test]
    fn escape_does_not_hide_a_bar_that_is_already_hidden() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer(&fake, vec![DismissTrigger::Escape]);
        state.floating_surfaces.clear();
        state.bars[0].visibility = Visibility::Hidden;

        assert!(!handle_key(&mut state, ESC));
        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());
    }

    #[test]
    fn other_keys_and_keyboard_leave_never_hide_the_bar() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer(&fake, vec![DismissTrigger::Escape]);
        state.floating_surfaces.clear();

        assert!(!handle_key(&mut state, 30));
        let bar_surface = state.bars[0].surface.clone();
        state.keyboard.forget_focus(&bar_surface);
        assert!(!handle_key(&mut state, ESC));
        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());
        assert_eq!(state.bars[0].visibility, Visibility::Shown);
    }

    #[test]
    fn escape_without_a_channel_to_the_app_only_closes_popups() {
        let fake = Fake::new();
        let (mut state, _ui_rx) = drawer(&fake, vec![DismissTrigger::Escape]);
        state.floating_surfaces.clear();
        state.ui_tx = None;

        assert!(!handle_key(&mut state, ESC));
    }

    #[test]
    fn escape_hides_only_the_bar_that_holds_the_focus() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer(&fake, vec![DismissTrigger::Escape]);
        state.floating_surfaces.clear();
        state.bars.push(fake.bar("HDMI-A-1", 1));
        state.keyboard.set_focus(state.bars[1].surface.clone());

        assert!(handle_key(&mut state, ESC));
        // The bar on HDMI-A-1 is the one that asked.
        assert_eq!(
            requested(&mut ui_rx),
            [UiCommand::HideBar(BarSite::new(
                BarName::main(),
                MonitorId::new("HDMI-A-1")
            ))]
        );
    }
    /// Gives the first bar a mapped backdrop and puts the pointer on it.
    fn on_backdrop(fake: &Fake, state: &mut WaylandState) {
        fake.map_backdrop_of(state, 0);
        let surface = state.bars[0].backdrop.as_ref().unwrap().surface().clone();
        state.pointer_surface = Some(surface);
    }

    /// The drawer of `drawer`, with a mapped backdrop under the pointer.
    fn drawer_with_backdrop(
        fake: &Fake,
        dismiss: Vec<DismissTrigger>,
    ) -> (WaylandState, Receiver<UiCommand>) {
        let (mut state, ui_rx) = drawer(fake, dismiss);
        on_backdrop(fake, &mut state);
        (state, ui_rx)
    }

    fn press(state: &mut WaylandState) {
        handle_pointer_button(state, LEFT, PRESSED);
    }

    #[test]
    fn a_press_outside_hides_a_bar_that_lists_click_outside() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) =
            drawer_with_backdrop(&fake, vec![DismissTrigger::ClickOutside]);
        state.floating_surfaces.clear();

        press(&mut state);

        assert_eq!(requested(&mut ui_rx), [hide_of_main()]);
    }

    #[test]
    fn a_press_outside_closes_the_popups_first_and_the_next_one_hides_the_bar() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) =
            drawer_with_backdrop(&fake, vec![DismissTrigger::ClickOutside]);

        press(&mut state);
        assert!(!state.floating_surfaces.contains_key(&popup_kind()));
        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());

        press(&mut state);
        assert_eq!(requested(&mut ui_rx), [hide_of_main()]);
    }

    #[test]
    fn a_press_outside_does_nothing_for_a_bar_that_lists_only_escape() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) = drawer_with_backdrop(&fake, vec![DismissTrigger::Escape]);

        press(&mut state);

        assert!(
            state.floating_surfaces.contains_key(&popup_kind()),
            "popups stay"
        );
        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());
        let surface = id(state.bars[0].backdrop.as_ref().unwrap().surface());
        let requests = fake.requests();
        let last = requests.iter().rfind(|request| request.object == surface);
        assert_eq!(last.map(|request| request.opcode), Some(COMMIT), "unmapped");
    }

    #[test]
    fn the_release_on_the_backdrop_never_hides_the_bar() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) =
            drawer_with_backdrop(&fake, vec![DismissTrigger::ClickOutside]);
        state.floating_surfaces.clear();

        handle_pointer_button(&mut state, LEFT, RELEASED);

        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());
    }

    #[test]
    fn a_press_outside_does_not_hide_a_hidden_bar() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) =
            drawer_with_backdrop(&fake, vec![DismissTrigger::ClickOutside]);
        state.floating_surfaces.clear();
        state.bars[0].visibility = Visibility::Hidden;

        press(&mut state);

        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());
    }

    #[test]
    fn a_press_outside_without_a_channel_to_the_app_only_closes_popups() {
        let fake = Fake::new();
        let (mut state, _ui_rx) = drawer_with_backdrop(&fake, vec![DismissTrigger::ClickOutside]);
        state.ui_tx = None;

        assert_eq!(press_outside(&mut state, 0), DismissOutcome::ClosedPopups);
        assert_eq!(press_outside(&mut state, 0), DismissOutcome::Ignored);
    }

    #[test]
    fn a_press_outside_hides_only_the_bar_of_that_backdrop() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) =
            drawer_with_backdrop(&fake, vec![DismissTrigger::ClickOutside]);
        state.floating_surfaces.clear();
        state.bars.push(fake.bar("HDMI-A-1", 1));
        fake.map_backdrop_of(&mut state, 1);

        press(&mut state);

        assert_eq!(requested(&mut ui_rx), [hide_of_main()]);
    }

    #[test]
    fn a_press_inside_the_bar_or_its_popup_never_hides_it() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) =
            drawer_with_backdrop(&fake, vec![DismissTrigger::ClickOutside]);
        let popup_surface = state.floating_surfaces[&popup_kind()].surface.clone();

        state.pointer_surface = Some(state.bars[0].surface.clone());
        press(&mut state);
        state.pointer_surface = Some(popup_surface);
        press(&mut state);

        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());
        assert!(state.floating_surfaces.contains_key(&popup_kind()));
    }

    #[test]
    fn scroll_and_motion_on_the_backdrop_do_nothing() {
        let fake = Fake::new();
        let (mut state, mut ui_rx) =
            drawer_with_backdrop(&fake, vec![DismissTrigger::ClickOutside]);

        handle_pointer_motion(&mut state, (10.0, 10.0));
        handle_pointer_axis(
            &mut state,
            WEnum::Value(wl_pointer::Axis::VerticalScroll),
            5.0,
        );

        assert_eq!(requested(&mut ui_rx), Vec::<UiCommand>::new());
        assert!(state.floating_surfaces.contains_key(&popup_kind()));
    }

    #[test]
    fn the_outcome_names_what_each_trigger_did() {
        let fake = Fake::new();
        let (mut state, _ui_rx) = drawer(&fake, vec![DismissTrigger::Escape]);

        let first = dismiss_bar(&mut state, 0, DismissTrigger::Escape);
        let second = dismiss_bar(&mut state, 0, DismissTrigger::Escape);
        let third = dismiss_bar(&mut state, 0, DismissTrigger::ClickOutside);

        assert_eq!(
            [first, second, third],
            [
                DismissOutcome::ClosedPopups,
                DismissOutcome::RequestedHide,
                DismissOutcome::Ignored
            ]
        );
    }
}
