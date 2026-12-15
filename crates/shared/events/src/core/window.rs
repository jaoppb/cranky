//! Window-manager events (workspaces, monitors, windows) and their identifier types.

use crate::state::workspaces::{MonitorName, WorkspaceId, WorkspaceName};

/// The address Hyprland gives a window.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowAddress(String);
impl WindowAddress {
    /// Wraps an address as Hyprland reported it.
    #[must_use]
    pub fn new(addr: impl Into<String>) -> Self {
        Self(addr.into())
    }
}

/// The title of a window.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowTitle(String);
impl WindowTitle {
    /// Wraps a title as reported.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self(title.into())
    }
}

/// A change Hyprland reports on its event socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowManagerEvent {
    /// A workspace became the active one.
    WorkspaceActivated {
        /// The workspace that became active.
        id: WorkspaceId,
        /// The name of that workspace.
        name: WorkspaceName,
    },
    /// A monitor took the focus.
    MonitorFocused {
        /// The monitor that took the focus.
        monitor_name: MonitorName,
        /// The workspace it shows.
        workspace_id: WorkspaceId,
    },
    /// A workspace was created.
    WorkspaceCreated {
        /// The new workspace.
        id: WorkspaceId,
        /// The name of the new workspace.
        name: WorkspaceName,
    },
    /// A workspace was destroyed.
    WorkspaceDestroyed {
        /// The workspace that was destroyed.
        id: WorkspaceId,
        /// The name it had.
        name: WorkspaceName,
    },
    /// A workspace moved to another monitor.
    WorkspaceMoved {
        /// The workspace that moved.
        id: WorkspaceId,
        /// The name of that workspace.
        name: WorkspaceName,
        /// The monitor it moved to.
        monitor_name: MonitorName,
    },
    /// A workspace was renamed.
    WorkspaceRenamed {
        /// The workspace that was renamed.
        id: WorkspaceId,
        /// The name it has now.
        new_name: WorkspaceName,
    },
    /// A monitor showed or hid a special workspace.
    SpecialWorkspaceActivated {
        /// The special workspace it shows, or `None` when it closed.
        id: Option<WorkspaceId>,
        /// The name of that workspace, if there is one.
        name: Option<WorkspaceName>,
        /// The monitor that shows it.
        monitor_name: MonitorName,
    },
    /// A monitor was unplugged.
    MonitorRemoved {
        /// The monitor that went away.
        name: MonitorName,
    },
    /// A monitor was plugged in.
    MonitorAdded {
        /// The monitor that appeared.
        name: MonitorName,
    },
    /// The window with the focus changed.
    ActiveWindowChanged {
        /// The window that has the focus now.
        address: WindowAddress,
    },
    /// A window's title changed.
    WindowTitleChanged {
        /// The window whose title changed.
        address: WindowAddress,
        /// The title it has now.
        title: WindowTitle,
    },
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl WindowAddress {
        #[must_use]
        pub(crate) fn as_str(&self) -> &str {
            &self.0
        }
    }

    impl WindowTitle {
        #[must_use]
        pub(crate) fn as_str(&self) -> &str {
            &self.0
        }
    }
}
