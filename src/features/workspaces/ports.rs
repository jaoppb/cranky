use thiserror::Error;

#[derive(Error, Debug)]
pub(super) enum WindowManagerError {
    #[error("Window manager IPC error: {reason}")]
    IpcError { reason: String },
}

pub(super) type WindowManagerState = (
    std::collections::BTreeMap<
        cranky_events::state::workspaces::WorkspaceId,
        cranky_events::state::workspaces::Workspace,
    >,
    std::collections::BTreeMap<
        cranky_events::state::workspaces::MonitorName,
        cranky_events::state::workspaces::Monitor,
    >,
    Option<cranky_events::state::workspaces::MonitorName>,
);

pub(super) trait WindowManagerPort: Send + Sync {
    /// Retrieves the current state of the window manager.
    ///
    /// # Errors
    ///
    /// Returns [`WindowManagerError`] if querying the window manager fails.
    fn get_state(&self) -> Result<WindowManagerState, WindowManagerError>;
}
