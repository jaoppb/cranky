//! Which output has the compositor's focus, as the `focused` conditions of a bar's rules see it,
//! and the task that asks for a render when it moves.
use cranky_events::signals::SignalHub;
use cranky_primitives::MonitorFocus;
use cranky_render::layout_engine::domain::DisplayCommand;
use std::sync::Arc;
use tokio::sync::mpsc::Sender;

/// Whether `output` has the focus: it does when Hyprland says so, and also while no focused
/// monitor is known (before Hyprland reports, or without Hyprland), so a `focused = false` rule
/// never applies on a guess.
pub(super) fn monitor_focus(hub: &SignalHub, output: &str) -> MonitorFocus {
    let state = hub.hyprland_rx().borrow().clone();
    let focused = state
        .focused_monitor()
        .is_none_or(|name| name.as_str() == output);
    MonitorFocus::from(focused)
}

/// The monitor Hyprland reports as focused, if it reports one.
fn focused_name(hub: &SignalHub) -> Option<String> {
    let state = hub.hyprland_rx().borrow().clone();
    state
        .focused_monitor()
        .map(|name| name.as_str().to_string())
}

/// Starts following the focus on the current runtime, if there is one: whenever the focused
/// monitor changes and some bar has a `focused` rule, it asks for a render, which resolves every
/// bar again.
pub(super) fn spawn_focus_watcher(hub: Arc<SignalHub>, command_tx: Sender<DisplayCommand>) {
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        runtime.spawn(watch_focus(hub, command_tx));
    }
}

/// Asks for a render each time the focused monitor changes and a bar depends on it, until the
/// hub is gone.
async fn watch_focus(hub: Arc<SignalHub>, command_tx: Sender<DisplayCommand>) {
    let mut changes = hub.hyprland_rx();
    let mut last = focused_name(&hub);
    while changes.changed().await.is_ok() {
        let now = focused_name(&hub);
        if now == last {
            continue;
        }
        last = now;
        if hub.config_rx().borrow().bars().watches_focus() {
            let _ = command_tx.send(DisplayCommand::RequestRender).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{monitor_focus, spawn_focus_watcher};
    use cranky_config::domain::{BarConfig, BarOverrides, BarRule, BarSize, BarsConfig, Config};
    use cranky_events::signals::{HyprlandState, SignalHub};
    use cranky_events::state::workspaces::MonitorName;
    use cranky_primitives::MonitorFocus;
    use cranky_render::layout_engine::domain::DisplayCommand;
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::Duration;

    /// A config whose bar has an unfocused rule.
    fn watching_config() -> Config {
        let overrides = BarOverrides::default().with_size(BarSize::Pixels(20));
        let rules = BarRule::new(None, Some(MonitorFocus::Unfocused), overrides)
            .into_iter()
            .collect();
        let bar = BarConfig::default().with_rules(rules);
        Config::default().with_bars(BarsConfig::new(vec![bar]))
    }

    fn focus_on(hub: &SignalHub, monitor: &str) {
        let focused = Some(MonitorName::new(monitor));
        let state = HyprlandState::new(BTreeMap::new(), BTreeMap::new(), focused);
        hub.hyprland_tx().send(state).expect("hyprland");
    }

    #[test]
    fn test_a_monitor_is_focused_when_no_focus_is_known_or_it_holds_it() {
        let hub = SignalHub::new(Config::default());
        assert_eq!(monitor_focus(&hub, "DP-1"), MonitorFocus::Focused);

        focus_on(&hub, "DP-1");
        assert_eq!(monitor_focus(&hub, "DP-1"), MonitorFocus::Focused);
        assert_eq!(monitor_focus(&hub, "HDMI-A-1"), MonitorFocus::Unfocused);
    }

    #[test]
    fn test_a_focus_move_asks_for_a_render_when_a_bar_has_a_focused_rule() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(watching_config()));
            let (command_tx, mut command_rx) = tokio::sync::mpsc::channel(4);
            spawn_focus_watcher(hub.clone(), command_tx);
            tokio::task::yield_now().await;

            focus_on(&hub, "DP-1");

            let command = tokio::time::timeout(Duration::from_secs(2), command_rx.recv()).await;
            assert!(matches!(command, Ok(Some(DisplayCommand::RequestRender))));
        });
    }

    #[test]
    fn test_a_focus_move_asks_for_nothing_when_no_bar_looks_at_focus() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(Config::default()));
            let (command_tx, mut command_rx) = tokio::sync::mpsc::channel(4);
            spawn_focus_watcher(hub.clone(), command_tx);
            tokio::task::yield_now().await;

            focus_on(&hub, "DP-1");
            tokio::time::sleep(Duration::from_millis(100)).await;

            assert!(command_rx.try_recv().is_err());
        });
    }

    #[test]
    fn test_a_state_change_that_keeps_the_focused_monitor_asks_for_nothing() {
        cranky_test_utils::block_on(async {
            let hub = Arc::new(SignalHub::new(watching_config()));
            focus_on(&hub, "DP-1");
            let (command_tx, mut command_rx) = tokio::sync::mpsc::channel(4);
            spawn_focus_watcher(hub.clone(), command_tx);
            tokio::task::yield_now().await;

            focus_on(&hub, "DP-1");
            tokio::time::sleep(Duration::from_millis(100)).await;

            assert!(command_rx.try_recv().is_err());
        });
    }
}
