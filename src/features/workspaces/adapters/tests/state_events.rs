//! A `HyprlandState` that applies workspace events stays consistent by the adapter's own check.

use crate::features::workspaces::adapters::hyprland::HyprlandAdapter;
use crate::shared::events::core::WindowManagerEvent;
use crate::shared::events::signals::hyprland::HyprlandState;
use crate::shared::events::state::workspaces::{Monitor, MonitorName, WorkspaceId, WorkspaceName};
use std::collections::BTreeMap;

/// The monitor workspace `id` is on, or `None` when it is unknown or on no monitor.
fn monitor_of(state: &HyprlandState, id: i32) -> Option<&MonitorName> {
    state.workspaces().get(&WorkspaceId::new(id))?.monitor()
}

/// The workspace `monitor` shows; the monitor must be known.
fn active_workspace_of<'state>(state: &'state HyprlandState, monitor: &str) -> &'state WorkspaceId {
    state
        .monitors()
        .get(&MonitorName::new(monitor))
        .unwrap()
        .active_workspace_id()
}

/// The single monitor `name`, showing workspace `active`.
fn only_monitor(name: &str, active: i32) -> BTreeMap<MonitorName, Monitor> {
    let monitor = Monitor::new(MonitorName::new(name), WorkspaceId::new(active), None);
    BTreeMap::from([(MonitorName::new(name), monitor)])
}

#[test]
fn test_workspace_creation_and_activation_with_monitor_inference() {
    let monitors = only_monitor("HEADLESS-1", 1);
    let focused = Some(MonitorName::new("HEADLESS-1"));
    let mut state = HyprlandState::new(BTreeMap::new(), monitors, focused);

    // createworkspacev2>>4,4
    state.apply_event(&WindowManagerEvent::WorkspaceCreated {
        id: WorkspaceId::new(4),
        name: WorkspaceName::new("4"),
    });
    assert_eq!(monitor_of(&state, 4), Some(&MonitorName::new("HEADLESS-1")));

    // workspacev2>>4,4
    state.apply_event(&WindowManagerEvent::WorkspaceActivated {
        id: WorkspaceId::new(4),
        name: WorkspaceName::new("4"),
    });
    assert_eq!(
        active_workspace_of(&state, "HEADLESS-1"),
        &WorkspaceId::new(4)
    );

    // Inconsistency validator must pass with zero inconsistencies
    let incs = HyprlandAdapter::find_state_inconsistencies(&state);
    assert!(
        incs.is_empty(),
        "Expected no inconsistencies, got: {incs:?}"
    );
}
