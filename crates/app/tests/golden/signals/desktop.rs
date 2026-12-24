//! Hyprland workspaces and the drawer's visibility.

use cranky_config::domain::Visibility;
use cranky_events::signals::{BarSite, BarState, HyprlandState, SignalHub, SignalKind};
use cranky_events::state::workspaces::{
    Monitor, MonitorName, Workspace, WorkspaceId, WorkspaceName,
};
use cranky_primitives::{BarName, MonitorId};
use std::collections::BTreeMap;

/// A workspace: its id, name and monitor.
type Place<'a> = (WorkspaceId, &'a str, &'a str);

/// A monitor: its name, the workspace it shows and the special one open over it.
type Screen<'a> = (&'a str, i32, Option<WorkspaceId>);

/// Publishes `places` and `screens`, with the monitor `focused` focused.
fn publish(
    hub: &SignalHub,
    (places, screens): (&[Place<'_>], &[Screen<'_>]),
    focused: &str,
) -> Vec<SignalKind> {
    let workspaces: BTreeMap<_, _> = places.iter().map(workspace).collect();
    let monitors: BTreeMap<_, _> = screens.iter().map(monitor).collect();
    let state = HyprlandState::new(workspaces, monitors, Some(MonitorName::new(focused)));
    hub.hyprland_tx().send_replace(state);
    vec![SignalKind::Hyprland]
}

fn workspace((id, name, monitor): &Place<'_>) -> (WorkspaceId, Workspace) {
    let value = Workspace::new(
        id.clone(),
        WorkspaceName::new(*name),
        Some(MonitorName::new(*monitor)),
    );
    (id.clone(), value)
}

fn monitor((name, active, special): &Screen<'_>) -> (MonitorName, Monitor) {
    let value = Monitor::new(
        MonitorName::new(*name),
        WorkspaceId::new(*active),
        special.clone(),
    );
    (MonitorName::new(*name), value)
}

const fn numbered() -> [Place<'static>; 4] {
    [
        (WorkspaceId::new(1), "1", "DP-1"),
        (WorkspaceId::new(2), "2", "DP-1"),
        (WorkspaceId::new(3), "3", "DP-1"),
        (WorkspaceId::new(4), "4", "DP-2"),
    ]
}

const SCREENS: [Screen<'static>; 2] = [("DP-1", 2, None), ("DP-2", 4, None)];

/// Workspaces 1 to 3 on DP-1, 2 active, and 4 on DP-2.
pub(crate) fn workspaces(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, (&numbered(), &SCREENS), "DP-1")
}

/// The same, with DP-2 focused.
pub(crate) fn unfocused(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, (&numbered(), &SCREENS), "DP-2")
}

/// A workspace and a special workspace with long names.
pub(crate) fn long_names(hub: &SignalHub) -> Vec<SignalKind> {
    let places = [
        (
            WorkspaceId::new(1),
            "quarterly planning and budget review with the whole department",
            "DP-1",
        ),
        (
            WorkspaceId::special("special:music players and long running background jobs"),
            "special:music players and long running background jobs",
            "DP-1",
        ),
    ];
    publish(hub, (&places, &[("DP-1", 1, None)]), "DP-1")
}

/// `special:scratch` open over workspace 2.
pub(crate) fn special_open(hub: &SignalHub) -> Vec<SignalKind> {
    let special = WorkspaceId::special("special:scratch");
    let mut places = numbered().to_vec();
    places.push((special.clone(), "special:scratch", "DP-1"));
    let screens = [("DP-1", 2, Some(special)), ("DP-2", 4, None)];
    publish(hub, (&places, &screens), "DP-1")
}

fn drawer(hub: &SignalHub, visibility: Visibility) -> Vec<SignalKind> {
    let Ok(name) = BarName::new("drawer") else {
        return Vec::new();
    };
    let site = BarSite::new(name, MonitorId::new("DP-1"));
    let states = std::iter::once((site, BarState::new(visibility))).collect();
    hub.bars_tx().send_replace(states);
    vec![SignalKind::Bars]
}

/// The drawer is hidden.
pub(crate) fn drawer_hidden(hub: &SignalHub) -> Vec<SignalKind> {
    drawer(hub, Visibility::Hidden)
}

/// The drawer shows on DP-1.
pub(crate) fn drawer_shown(hub: &SignalHub) -> Vec<SignalKind> {
    drawer(hub, Visibility::Shown)
}
