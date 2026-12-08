//! Dismissing a bar with the Escape key: which bar a key that reached one of its surfaces
//! belongs to, what closes before the bar does, and the request that hides it.

use super::bar_teardown::is_owned_by;
use super::floating_lifecycle::{TeardownCause, teardown_floating};
use super::state::WaylandState;
use cranky_config::domain::Visibility;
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
    close_popups_of(state, index) || request_hide(state, index)
}

/// The index of the bar `focus` belongs to: its own surface, or a popup or panel it owns.
fn owning_bar(state: &WaylandState, focus: &WlSurface) -> Option<usize> {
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
fn close_popups_of(state: &mut WaylandState, index: usize) -> bool {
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

/// Asks the app to hide the bar at `index`, when it is shown and lists `escape` in its `dismiss`.
/// Returns whether it asked.
fn request_hide(state: &WaylandState, index: usize) -> bool {
    let (Some(bar), Some(ui_tx)) = (state.bars.get(index), state.ui_tx.as_ref()) else {
        return false;
    };
    let site = BarSite::new(bar.bar_name.clone(), MonitorId::new(&bar.output_name));
    if bar.visibility != Visibility::Shown || !state.dismisses_on_escape(site.bar(), site.output())
    {
        return false;
    }
    log_hide_requested(&site);
    ui_tx.send_ui_command(UiCommand::HideBar(site));
    true
}

/// Logs that Escape asked for the bar at `site` to be hidden.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_hide_requested(site: &BarSite) {
    debug!(
        "Escape dismisses bar {} on output {}",
        site.bar().as_str(),
        site.output().as_str()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::wayland::dispatch_seat::handle_key;
    use crate::adapters::wayland::keyboard::KeyboardInput;
    use crate::adapters::wayland::tests::fixture::pointer::popup;
    use crate::adapters::wayland::tests::fixture::{Fake, popup_kind};
    use cranky_config::domain::{BarConfig, BarsConfig, Config, DismissTrigger, KeyboardMode};
    use cranky_primitives::BarName;
    use tokio::sync::mpsc::{Receiver, channel};

    const ESC: u32 = 1;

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
}
