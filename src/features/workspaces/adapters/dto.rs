//! Shapes of Hyprland's JSON replies to `j/monitors` and `j/workspaces`, and their mapping into
//! domain types.
use crate::features::workspaces::domain::{
    Monitor, MonitorName, Workspace, WorkspaceId, WorkspaceName,
};
use crate::shared::primitives::MonitorFocus;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct HyprWorkspaceDto {
    /// Absent on a special workspace in Hyprland 0.57.2, which is then keyed by its name.
    #[serde(default)]
    pub(crate) id: Option<i32>,
    pub(crate) name: String,
    pub(crate) monitor: String,
}

impl HyprWorkspaceDto {
    #[must_use]
    pub(crate) fn into_domain(self) -> Workspace {
        let id = self
            .id
            .map_or_else(|| WorkspaceId::special(&self.name), WorkspaceId::new);
        Workspace::new(
            id,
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

/// A monitor's special workspace. Older Hyprland reports its `id`, and `id: 0` when none is
/// open. 0.57.2 reports no `id` at all, only the `name` of the open one, and an empty `name`
/// when none is open.
#[derive(Deserialize)]
pub(crate) struct HyprSpecialWorkspaceDto {
    #[serde(default)]
    pub(crate) id: Option<i32>,
    #[serde(default)]
    pub(crate) name: String,
}

impl HyprSpecialWorkspaceDto {
    fn into_domain(self) -> Option<WorkspaceId> {
        match self.id {
            Some(0) => None,
            Some(number) => Some(WorkspaceId::new(number)),
            None if self.name.is_empty() => None,
            None => Some(WorkspaceId::special(self.name)),
        }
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
    fn test_open_special_workspace_without_id_is_keyed_by_name() {
        let monitor =
            parse(r#"{"address":"special:magic","type":"special","name":"special:magic"}"#);
        assert_eq!(
            monitor.special_workspace_id(),
            Some(&WorkspaceId::special("special:magic"))
        );
    }

    #[test]
    fn test_workspace_without_id_is_keyed_by_name() {
        let json = r#"{"address":"special:magic","type":"special","name":"special:magic","monitor":"eDP-1","monitorID":0,"windows":1}"#;
        let workspace = serde_json::from_str::<HyprWorkspaceDto>(json)
            .unwrap()
            .into_domain();
        assert_eq!(workspace.id(), &WorkspaceId::special("special:magic"));
        assert_eq!(workspace.monitor().unwrap().as_str(), "eDP-1");
    }

    #[test]
    fn test_workspace_with_id_keeps_its_number() {
        let json = r#"{"id":-98,"name":"special:magic","monitor":"eDP-1"}"#;
        let workspace = serde_json::from_str::<HyprWorkspaceDto>(json)
            .unwrap()
            .into_domain();
        assert_eq!(workspace.id(), &WorkspaceId::new(-98));
    }

    #[test]
    fn test_active_workspace_without_id_is_an_error() {
        let json = monitor_json(r#"{"id":0}"#, r#"{"name":"2"}"#);
        let error = serde_json::from_str::<HyprMonitorDto>(&json).err().unwrap();
        assert!(error.to_string().contains("missing field `id`"));
    }
}
