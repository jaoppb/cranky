//! Hyprland's wire formats: the JSON replies to `j/monitors` and `j/workspaces` with their mapping
//! into domain types, and the event lines of the event socket parsed into window manager events.
use crate::shared::events::core::{WindowAddress, WindowManagerEvent, WindowTitle};
use crate::shared::events::state::workspaces::{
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

#[must_use]
pub(super) fn parse_event(raw_line: &str) -> Option<WindowManagerEvent> {
    let (event_type, payload) = raw_line.trim().split_once(">>")?;

    match event_type {
        "workspacev2" => workspace_activated(payload),
        "focusedmonv2" => monitor_focused(payload),
        "createworkspacev2" => workspace_created(payload),
        "destroyworkspacev2" => workspace_destroyed(payload),
        "moveworkspacev2" => workspace_moved(payload),
        "renameworkspace" => workspace_renamed(payload),
        "activespecialv2" => special_workspace_activated(payload),
        "monitorremovedv2" => monitor_removed(payload),
        "monitoraddedv2" => monitor_added(payload),
        "activewindowv2" => Some(WindowManagerEvent::ActiveWindowChanged {
            address: WindowAddress::new(payload),
        }),
        "windowtitlev2" => window_title_changed(payload),
        _ => None,
    }
}

/// The workspace a payload field identifies: a number, or, on Hyprland 0.57 where a special
/// workspace has none, its `special:` name. Anything else identifies no workspace.
fn workspace_id(field: &str) -> Option<WorkspaceId> {
    if let Ok(number) = field.parse() {
        return Some(WorkspaceId::new(number));
    }
    field
        .starts_with("special:")
        .then(|| WorkspaceId::special(field))
}

/// Splits an `id,name` payload into a workspace id and the name, which keeps its commas.
fn id_and_name(payload: &str) -> Option<(WorkspaceId, WorkspaceName)> {
    let (id_str, name) = payload.split_once(',')?;
    Some((workspace_id(id_str)?, WorkspaceName::new(name)))
}

/// Splits a payload into its first three fields, the third keeping any further commas.
fn three_fields(payload: &str) -> Option<(&str, &str, &str)> {
    let mut parts = payload.splitn(3, ',');
    Some((parts.next()?, parts.next()?, parts.next()?))
}

/// The monitor name a `monitoraddedv2`/`monitorremovedv2` payload carries in its second field;
/// the id before it is never read.
fn monitor_name_field(payload: &str) -> Option<MonitorName> {
    let mut parts = payload.splitn(3, ',');
    let _id = parts.next()?;
    Some(MonitorName::new(parts.next()?))
}

/// Parses `workspacev2>>id,name`.
fn workspace_activated(payload: &str) -> Option<WindowManagerEvent> {
    let (id, name) = id_and_name(payload)?;
    Some(WindowManagerEvent::WorkspaceActivated { id, name })
}

/// Parses `focusedmonv2>>monitor,id`.
fn monitor_focused(payload: &str) -> Option<WindowManagerEvent> {
    let (mon_name, id_str) = payload.split_once(',')?;
    Some(WindowManagerEvent::MonitorFocused {
        monitor_name: MonitorName::new(mon_name),
        workspace_id: WorkspaceId::new(id_str.parse().ok()?),
    })
}

/// Parses `createworkspacev2>>id,name`.
fn workspace_created(payload: &str) -> Option<WindowManagerEvent> {
    let (id, name) = id_and_name(payload)?;
    Some(WindowManagerEvent::WorkspaceCreated { id, name })
}

/// Parses `destroyworkspacev2>>id,name`.
fn workspace_destroyed(payload: &str) -> Option<WindowManagerEvent> {
    let (id, name) = id_and_name(payload)?;
    Some(WindowManagerEvent::WorkspaceDestroyed { id, name })
}

/// Parses `moveworkspacev2>>id,name,monitor`.
fn workspace_moved(payload: &str) -> Option<WindowManagerEvent> {
    let (id_str, name, monitor_name) = three_fields(payload)?;
    Some(WindowManagerEvent::WorkspaceMoved {
        id: workspace_id(id_str)?,
        name: WorkspaceName::new(name),
        monitor_name: MonitorName::new(monitor_name),
    })
}

/// Parses `renameworkspace>>id,new_name`.
fn workspace_renamed(payload: &str) -> Option<WindowManagerEvent> {
    let (id, new_name) = id_and_name(payload)?;
    Some(WindowManagerEvent::WorkspaceRenamed { id, new_name })
}

/// Parses `activespecialv2>>id,name,monitor`: an id that is zero, empty or neither a number nor a
/// `special:` name closes the special workspace, and the name is kept only with an id and when it
/// is not empty.
fn special_workspace_activated(payload: &str) -> Option<WindowManagerEvent> {
    let (id_str, name_str, monitor_str) = three_fields(payload)?;
    let id = workspace_id(id_str).filter(|id| *id != WorkspaceId::new(0));
    let ws_name = if id.is_none() || name_str.is_empty() {
        None
    } else {
        Some(WorkspaceName::new(name_str))
    };
    Some(WindowManagerEvent::SpecialWorkspaceActivated {
        id,
        name: ws_name,
        monitor_name: MonitorName::new(monitor_str),
    })
}

/// Parses `monitorremovedv2>>id,name,description`.
fn monitor_removed(payload: &str) -> Option<WindowManagerEvent> {
    let name = monitor_name_field(payload)?;
    Some(WindowManagerEvent::MonitorRemoved { name })
}

/// Parses `monitoraddedv2>>id,name,description`.
fn monitor_added(payload: &str) -> Option<WindowManagerEvent> {
    let name = monitor_name_field(payload)?;
    Some(WindowManagerEvent::MonitorAdded { name })
}

/// Parses `windowtitlev2>>address,title`.
fn window_title_changed(payload: &str) -> Option<WindowManagerEvent> {
    let (address, title) = payload.split_once(',')?;
    Some(WindowManagerEvent::WindowTitleChanged {
        address: WindowAddress::new(address),
        title: WindowTitle::new(title),
    })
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
