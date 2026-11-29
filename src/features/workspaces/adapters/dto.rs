//! Shapes of Hyprland's JSON replies to `j/monitors` and `j/workspaces`, and their mapping into
//! domain types.
use crate::features::workspaces::domain::{
    Monitor, MonitorName, Workspace, WorkspaceId, WorkspaceName,
};
use crate::shared::primitives::MonitorFocus;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct HyprWorkspaceDto {
    pub(crate) id: i32,
    pub(crate) name: String,
    pub(crate) monitor: String,
}

impl HyprWorkspaceDto {
    #[must_use]
    pub(crate) fn into_domain(self) -> Workspace {
        Workspace::new(
            WorkspaceId::new(self.id),
            WorkspaceName::new(self.name),
            Some(MonitorName::new(self.monitor)),
        )
    }
}

#[derive(Deserialize)]
pub(super) struct HyprMonitorDto {
    pub(crate) name: String,
    #[serde(rename = "activeWorkspace")]
    pub(crate) active_workspace: HyprActiveWorkspaceDto,
    #[serde(rename = "specialWorkspace")]
    pub(crate) special_workspace: HyprSpecialWorkspaceDto,
    /// `focused` in hyprctl's JSON, a bool.
    pub(crate) focused: MonitorFocus,
}

#[derive(Deserialize)]
pub(crate) struct HyprActiveWorkspaceDto {
    pub(crate) id: i32,
}

/// A monitor's special workspace. Hyprland omits `id` when none is active (0.57.2), and older
/// versions reported `id: 0` instead; both mean no special workspace.
#[derive(Deserialize)]
pub(crate) struct HyprSpecialWorkspaceDto {
    #[serde(default)]
    pub(crate) id: Option<i32>,
}

impl HyprSpecialWorkspaceDto {
    fn into_domain(self) -> Option<WorkspaceId> {
        self.id.filter(|id| *id != 0).map(WorkspaceId::new)
    }
}

impl HyprMonitorDto {
    #[must_use]
    pub(crate) fn into_domain(self) -> (Monitor, MonitorFocus) {
        let monitor = Monitor::new(
            MonitorName::new(self.name),
            WorkspaceId::new(self.active_workspace.id),
            self.special_workspace.into_domain(),
        );
        (monitor, self.focused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor_json(special: &str, active: &str) -> String {
        format!(
            r#"{{"name":"eDP-1","activeWorkspace":{active},"specialWorkspace":{special},"focused":true}}"#
        )
    }

    fn parse(special: &str) -> Monitor {
        let json = monitor_json(special, r#"{"id":2,"name":"2"}"#);
        let dto: HyprMonitorDto = serde_json::from_str(&json).unwrap();
        dto.into_domain().0
    }

    #[test]
    fn test_special_workspace_without_id_is_none() {
        let monitor = parse(r#"{"address":"","type":"","name":""}"#);
        assert_eq!(monitor.special_workspace_id(), None);
        assert_eq!(monitor.active_workspace_id(), &WorkspaceId::new(2));
    }

    #[test]
    fn test_special_workspace_with_zero_id_is_none() {
        let monitor = parse(r#"{"id":0,"name":""}"#);
        assert_eq!(monitor.special_workspace_id(), None);
    }

    #[test]
    fn test_special_workspace_with_id_is_kept() {
        let monitor = parse(r#"{"id":-98,"name":"special:scratch"}"#);
        assert_eq!(monitor.special_workspace_id(), Some(&WorkspaceId::new(-98)));
    }

    #[test]
    fn test_active_workspace_without_id_is_an_error() {
        let json = monitor_json(r#"{"id":0}"#, r#"{"name":"2"}"#);
        let error = serde_json::from_str::<HyprMonitorDto>(&json).err().unwrap();
        assert!(error.to_string().contains("missing field `id`"));
    }
}
