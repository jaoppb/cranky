//! The monitor scale and size signals, and the monitor list handed to scripts, built from
//! Wayland's monitors and Hyprland's workspace data.

use crate::state::workspaces::{Monitor, MonitorName, WorkspaceId};
use cranky_primitives::{MonitorFocus, ScriptMonitorInfo, ScriptWorkspaceId};

use super::HyprlandState;
use super::hub::{MonitorScalesMap, MonitorSizesMap, SignalHub};
use tokio::sync::watch;

impl SignalHub {
    /// A sender that replaces the scale of each monitor.
    #[must_use]
    pub fn monitor_scales_tx(&self) -> watch::Sender<MonitorScalesMap> {
        self.monitor_scales.0.clone()
    }

    /// A receiver for the scale of every monitor Wayland has announced; its keys are the monitors surfaces can be created on.
    #[must_use]
    pub fn monitor_scales_rx(&self) -> watch::Receiver<MonitorScalesMap> {
        self.monitor_scales.1.clone()
    }

    /// A sender that replaces the logical size of each monitor.
    #[must_use]
    pub fn monitor_sizes_tx(&self) -> watch::Sender<MonitorSizesMap> {
        self.monitor_sizes.0.clone()
    }

    /// A receiver for the logical size of every monitor whose size the compositor has told.
    #[must_use]
    pub fn monitor_sizes_rx(&self) -> watch::Receiver<MonitorSizesMap> {
        self.monitor_sizes.1.clone()
    }

    /// The script-facing monitor list. Iterates Wayland's monitor set (the
    /// only subsystem that knows whether a surface can exist at all) and
    /// enriches each entry with Hyprland's workspace data when available -
    /// a monitor Wayland knows about but Hyprland hasn't announced yet
    /// (see `monitoraddedv2`'s lag) still appears, just without workspace
    /// ids, rather than being silently absent from the list `render()` is
    /// being called for.
    #[must_use]
    pub fn get_monitor_infos(&self) -> Vec<ScriptMonitorInfo> {
        let hypr = self.hyprland_rx();
        let hypr_guard = hypr.borrow();
        let scales = self.monitor_scales_rx();
        let scales_guard = scales.borrow();
        let sizes = self.monitor_sizes_rx();
        let sizes_guard = sizes.borrow();

        let infos = scales_guard
            .iter()
            .map(|(mon_id, scale)| {
                let size = sizes_guard.get(mon_id).copied().into_iter();
                let info = size.fold(
                    ScriptMonitorInfo::from_id(mon_id),
                    ScriptMonitorInfo::with_size,
                );
                with_workspaces_of(info.with_scale(*scale), &hypr_guard)
            })
            .collect();
        drop(sizes_guard);
        drop(scales_guard);
        drop(hypr_guard);

        infos
    }
}

/// `info` with the focus and the workspaces Hyprland reports for its monitor, if it knows it.
fn with_workspaces_of(info: ScriptMonitorInfo, hypr: &HyprlandState) -> ScriptMonitorInfo {
    let name = info.id().as_str().to_string();
    let monitor = hypr.monitors().get(&MonitorName::new(&name));
    let focused = hypr.effective_focused_monitor();
    let is_focused =
        monitor.is_some() && focused.as_ref().map(MonitorName::as_str) == Some(name.as_str());
    let (active, special) = monitor.map_or((None, None), workspace_ids);
    info.with_name(name)
        .with_focused(MonitorFocus::from(is_focused))
        .with_workspaces(active, special)
}

/// The ids of the regular and the special workspace `monitor` shows, as scripts see them.
fn workspace_ids(monitor: &Monitor) -> (Option<i32>, Option<ScriptWorkspaceId>) {
    let active = match monitor.active_workspace_id() {
        WorkspaceId::Number(number) => Some(*number),
        WorkspaceId::Special(_) => None,
    };
    let special = monitor.special_workspace_id().map(|id| match id {
        WorkspaceId::Number(number) => ScriptWorkspaceId::Number(*number),
        WorkspaceId::Special(name) => ScriptWorkspaceId::Name(name.clone()),
    });
    (active, special)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::Config;
    use cranky_primitives::geometry::{Scale, Size};
    use std::collections::BTreeMap;

    #[test]
    fn test_get_monitor_infos_enriches_from_hyprland_when_known() {
        let hub = SignalHub::new(Config::default());

        let mut monitors = BTreeMap::new();
        monitors.insert(
            MonitorName::new("DP-1"),
            Monitor::new(MonitorName::new("DP-1"), WorkspaceId::new(4), None),
        );
        let h_state = HyprlandState::new(BTreeMap::new(), monitors, Some(MonitorName::new("DP-1")));
        hub.hyprland_tx().send(h_state).unwrap();

        let mut scales = hub.monitor_scales_rx().borrow().clone();
        scales.insert(cranky_primitives::MonitorId::new("DP-1"), Scale::new(2.0));
        hub.monitor_scales_tx().send(scales).unwrap();

        let infos = hub.get_monitor_infos();
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].name(), "DP-1");
        assert_eq!(infos[0].scale(), Scale::new(2.0));
        assert!(infos[0].is_focused());
        assert_eq!(infos[0].active_workspace_id(), Some(4));
    }

    #[test]
    fn test_get_monitor_infos_includes_monitor_unknown_to_hyprland() {
        let hub = SignalHub::new(Config::default());

        // Wayland knows about HDMI-A-1; Hyprland hasn't announced it yet
        // (monitoraddedv2 lag).
        let mut scales = hub.monitor_scales_rx().borrow().clone();
        scales.insert(
            cranky_primitives::MonitorId::new("HDMI-A-1"),
            Scale::new(1.0),
        );
        hub.monitor_scales_tx().send(scales).unwrap();

        let infos = hub.get_monitor_infos();
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].name(), "HDMI-A-1");
        assert_eq!(infos[0].size(), None);
        assert!(!infos[0].is_focused());
        assert_eq!(infos[0].active_workspace_id(), None);
        assert_eq!(infos[0].special_workspace_id(), None);
    }

    #[test]
    fn test_get_monitor_infos_gives_each_monitor_its_own_size_once_told() {
        let hub = SignalHub::new(Config::default());
        let [left, right] = ["DP-1", "DP-2"].map(cranky_primitives::MonitorId::new);
        let scales = [left.clone(), right].map(|id| (id, Scale::new(1.0)));
        hub.monitor_scales_tx().send(scales.into()).unwrap();
        hub.monitor_sizes_tx()
            .send([(left.clone(), Size::new(1080, 1920))].into())
            .unwrap();

        for info in hub.get_monitor_infos() {
            let told = (*info.id() == left).then(|| Size::new(1080, 1920));
            assert_eq!(info.size(), told);
        }
    }

    #[test]
    fn test_get_monitor_infos_excludes_monitor_unknown_to_wayland() {
        let hub = SignalHub::new(Config::default());

        // Hyprland reports a monitor Wayland has no surface for at all.
        let mut monitors = BTreeMap::new();
        monitors.insert(
            MonitorName::new("GHOST-1"),
            Monitor::new(MonitorName::new("GHOST-1"), WorkspaceId::new(1), None),
        );
        let h_state = HyprlandState::new(BTreeMap::new(), monitors, None);
        hub.hyprland_tx().send(h_state).unwrap();

        let infos = hub.get_monitor_infos();
        assert_eq!(infos, []);
    }

    #[test]
    fn test_get_monitor_infos_reports_the_special_workspace_shown_on_a_monitor() {
        let hub = SignalHub::new(Config::default());
        let mut monitors = BTreeMap::new();
        monitors.insert(
            MonitorName::new("DP-1"),
            Monitor::new(
                MonitorName::new("DP-1"),
                WorkspaceId::new(4),
                Some(WorkspaceId::new(-98)),
            ),
        );
        let h_state = HyprlandState::new(BTreeMap::new(), monitors, None);
        hub.hyprland_tx().send(h_state).unwrap();
        let mut scales = hub.monitor_scales_rx().borrow().clone();
        scales.insert(cranky_primitives::MonitorId::new("DP-1"), Scale::new(1.0));
        hub.monitor_scales_tx().send(scales).unwrap();

        let infos = hub.get_monitor_infos();
        assert_eq!(
            infos[0].special_workspace_id(),
            Some(&ScriptWorkspaceId::Number(-98))
        );
        assert!(infos[0].is_focused(), "the only monitor counts as focused");
    }

    #[test]
    fn test_get_monitor_infos_reports_a_special_workspace_without_a_number_by_name() {
        let hub = SignalHub::new(Config::default());
        let mut monitors = BTreeMap::new();
        monitors.insert(
            MonitorName::new("DP-1"),
            Monitor::new(
                MonitorName::new("DP-1"),
                WorkspaceId::new(4),
                Some(WorkspaceId::special("special:magic")),
            ),
        );
        let h_state = HyprlandState::new(BTreeMap::new(), monitors, None);
        hub.hyprland_tx().send(h_state).unwrap();
        let mut scales = hub.monitor_scales_rx().borrow().clone();
        scales.insert(cranky_primitives::MonitorId::new("DP-1"), Scale::new(1.0));
        hub.monitor_scales_tx().send(scales).unwrap();

        let infos = hub.get_monitor_infos();
        assert_eq!(
            infos[0].special_workspace_id(),
            Some(&ScriptWorkspaceId::Name("special:magic".into()))
        );
    }
}
