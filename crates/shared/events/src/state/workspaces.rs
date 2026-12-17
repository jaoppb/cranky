//! Value types for Hyprland workspaces and monitors, free of IPC and JSON concerns: the newtypes that
//! identify them, a workspace, a monitor and the dispatchers a script can ask Hyprland for.
use serde::Serialize;

/// What identifies a workspace: Hyprland's number, or the name of a special workspace, which
/// Hyprland 0.57 reports without any number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Hash)]
#[serde(untagged)]
pub enum WorkspaceId {
    /// A workspace with a number; special workspaces of older Hyprland have a negative one.
    Number(i32),
    /// A special workspace with no number, keyed by its name (`special:magic`).
    Special(String),
}

impl WorkspaceId {
    /// Wraps the number Hyprland gave a workspace.
    #[must_use]
    pub const fn new(id: i32) -> Self {
        Self::Number(id)
    }

    /// The id of the special workspace called `name`.
    #[must_use]
    pub fn special(name: impl Into<String>) -> Self {
        Self::Special(name.into())
    }
}

impl std::fmt::Display for WorkspaceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(number) => write!(f, "{number}"),
            Self::Special(name) => write!(f, "{name}"),
        }
    }
}

/// A Hyprland dispatcher a script asked for, carrying its argument as data so it never passes
/// through a shell or is spliced unescaped into Hyprland's Lua.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub enum HyprlandDispatch {
    /// Shows or hides the special workspace with this name (without the `special:` prefix).
    ToggleSpecial(String),
    /// Focuses the workspace with this number.
    FocusWorkspace(i32),
}

/// The name of a monitor.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Hash)]
pub struct MonitorName(String);

impl MonitorName {
    /// Wraps a monitor name as reported.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    /// The monitor name as reported.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for MonitorName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The name of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Hash)]
pub struct WorkspaceName(String);

impl WorkspaceName {
    /// Wraps a workspace name as reported.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }
}

impl std::fmt::Display for WorkspaceName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// One monitor with the workspaces it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Monitor {
    name: MonitorName,
    active_workspace_id: WorkspaceId,
    special_workspace_id: Option<WorkspaceId>,
}

impl Monitor {
    /// The monitor `name` showing `active_workspace_id`, and a special workspace when it has one.
    #[must_use]
    pub const fn new(
        name: MonitorName,
        active_workspace_id: WorkspaceId,
        special_workspace_id: Option<WorkspaceId>,
    ) -> Self {
        Self {
            name,
            active_workspace_id,
            special_workspace_id,
        }
    }

    /// The monitor's name.
    #[must_use]
    pub const fn name(&self) -> &MonitorName {
        &self.name
    }

    /// The workspace the monitor shows.
    #[must_use]
    pub const fn active_workspace_id(&self) -> &WorkspaceId {
        &self.active_workspace_id
    }

    pub(crate) fn set_active_workspace(&mut self, id: WorkspaceId) {
        self.active_workspace_id = id;
    }

    pub(crate) fn set_special_workspace(&mut self, id: Option<WorkspaceId>) {
        self.special_workspace_id = id;
    }

    /// The special workspace the monitor shows, if any.
    #[must_use]
    pub const fn special_workspace_id(&self) -> Option<&WorkspaceId> {
        self.special_workspace_id.as_ref()
    }
}

/// One workspace with the monitor it is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Workspace {
    id: WorkspaceId,
    name: WorkspaceName,
    monitor: Option<MonitorName>,
}

impl Workspace {
    /// The workspace `id` named `name`, on `monitor` when there is one.
    #[must_use]
    pub const fn new(id: WorkspaceId, name: WorkspaceName, monitor: Option<MonitorName>) -> Self {
        Self { id, name, monitor }
    }

    /// The workspace's id.
    #[must_use]
    pub const fn id(&self) -> &WorkspaceId {
        &self.id
    }

    /// The workspace's name.
    #[must_use]
    pub const fn name(&self) -> &WorkspaceName {
        &self.name
    }

    /// The monitor the workspace is on, if any.
    #[must_use]
    pub const fn monitor(&self) -> Option<&MonitorName> {
        self.monitor.as_ref()
    }

    pub(crate) fn set_monitor(&mut self, monitor: MonitorName) {
        self.monitor = Some(monitor);
    }
}

#[cfg(test)]
mod tests {
    use super::{Monitor, MonitorName, Workspace, WorkspaceId, WorkspaceName};

    #[test]
    fn test_workspace_id() {
        let id = WorkspaceId::new(42);
        assert_eq!(id, WorkspaceId::new(42));
    }

    #[test]
    fn test_monitor_name() {
        let name = MonitorName::new("DP-1");
        assert_eq!(name.as_str(), "DP-1");
    }

    #[test]
    fn test_workspace_name() {
        let name = WorkspaceName::new("1");
        assert_eq!(name, WorkspaceName::new("1"));
    }

    #[test]
    fn test_workspace_operations() {
        let mut workspace = Workspace::new(WorkspaceId::new(1), WorkspaceName::new("1"), None);
        assert_eq!(*workspace.id(), WorkspaceId::new(1));
        assert_eq!(workspace.name(), &WorkspaceName::new("1"));
        assert_eq!(workspace.monitor(), None);

        workspace.set_monitor(MonitorName::new("eDP-1"));
        assert_eq!(workspace.monitor(), Some(&MonitorName::new("eDP-1")));
    }

    #[test]
    fn test_display_and_as_str() {
        let ws_id = WorkspaceId::new(5);
        let mon = MonitorName::new("DP-1");
        let ws_name = WorkspaceName::new("work");

        assert_eq!(format!("{ws_id}"), "5");
        assert_eq!(format!("{mon}"), "DP-1");
        assert_eq!(format!("{ws_name}"), "work");
        assert_eq!(ws_name.as_str(), "work");
    }

    #[test]
    fn test_monitor_operations() {
        let mut monitor = Monitor::new(MonitorName::new("DP-1"), WorkspaceId::new(1), None);
        assert_eq!(monitor.name(), &MonitorName::new("DP-1"));
        assert_eq!(*monitor.active_workspace_id(), WorkspaceId::new(1));

        monitor.set_active_workspace(WorkspaceId::new(2));
        assert_eq!(*monitor.active_workspace_id(), WorkspaceId::new(2));

        monitor.set_special_workspace(Some(WorkspaceId::new(3)));
        assert_eq!(monitor.special_workspace_id(), Some(&WorkspaceId::new(3)));
    }

    /// Scripts read a workspace id as a number, or as the name of a special workspace without one.
    #[test]
    fn test_workspace_id_serializes_as_a_number_or_a_name() {
        assert_eq!(serde_json::to_string(&WorkspaceId::new(4)).unwrap(), "4");
        assert_eq!(
            serde_json::to_string(&WorkspaceId::special("special:magic")).unwrap(),
            r#""special:magic""#
        );
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl WorkspaceName {
        #[must_use]
        pub(crate) fn as_str(&self) -> &str {
            &self.0
        }
    }
}
