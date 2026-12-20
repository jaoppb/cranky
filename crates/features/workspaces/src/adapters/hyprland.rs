//! Implements the window manager port on Hyprland and runs the loop that feeds its events to the
//! hub, over the raw access to Hyprland's command and event sockets, behind a trait so tests can
//! fake them.
use super::parser::{HyprMonitorDto, HyprWorkspaceDto};
use super::signal_loop::run_event_loop;
use crate::ports::{WindowManagerError, WindowManagerPort, WindowManagerState};
use cranky_events::signals::SignalHub;
use cranky_events::state::workspaces::{Monitor, MonitorName, Workspace, WorkspaceId};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use thiserror::Error;

/// Reads Hyprland's workspaces and monitors over its IPC sockets and follows its events.
#[derive(Clone)]
pub struct HyprlandAdapter {
    provider: Arc<dyn HyprlandProvider>,
}

impl std::fmt::Debug for HyprlandAdapter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HyprlandAdapter")
            .finish_non_exhaustive()
    }
}

impl HyprlandAdapter {
    /// An adapter that finds Hyprland's sockets through `app_env`.
    #[must_use]
    pub fn new(app_env: std::sync::Arc<cranky_env::domain::AppEnvironment>) -> Self {
        Self {
            provider: Arc::new(RealHyprlandProvider::new(app_env)),
        }
    }

    /// Runs a background loop that listens to Hyprland event socket and pushes updates to the `SignalHub`.
    pub async fn run(self, hub: Arc<SignalHub>) {
        run_event_loop(self.clone(), self.provider.clone(), hub).await;
    }
}

impl WindowManagerPort for HyprlandAdapter {
    fn get_state(&self) -> Result<WindowManagerState, WindowManagerError> {
        let _span = tracing::info_span!("get_state").entered();
        self.query_state()
            .inspect_err(|error| tracing::error!(%error))
    }
}

impl HyprlandAdapter {
    fn query_state(&self) -> Result<WindowManagerState, WindowManagerError> {
        let (ws_json, mon_json) = self.query_json()?;
        let workspaces = parse_workspaces(&ws_json)?;
        let (monitors, focused_monitor) = parse_monitors(&mon_json)?;
        Ok((workspaces, monitors, focused_monitor))
    }

    /// Queries Hyprland's workspaces, then its monitors, as raw JSON.
    fn query_json(&self) -> Result<(String, String), WindowManagerError> {
        let ws_json =
            self.provider
                .query_workspaces()
                .map_err(|error| WindowManagerError::IpcError {
                    reason: format!("Failed to get workspaces: {error}"),
                })?;
        let mon_json =
            self.provider
                .query_monitors()
                .map_err(|error| WindowManagerError::IpcError {
                    reason: format!("Failed to get monitors: {error}"),
                })?;
        Ok((ws_json, mon_json))
    }
}

/// The monitors keyed by name, and the name of the focused one.
type FocusedMonitors = (BTreeMap<MonitorName, Monitor>, Option<MonitorName>);

/// Parses Hyprland's workspaces JSON into workspaces keyed by id.
fn parse_workspaces(ws_json: &str) -> Result<BTreeMap<WorkspaceId, Workspace>, WindowManagerError> {
    Ok(serde_json::from_str::<Vec<HyprWorkspaceDto>>(ws_json)
        .map_err(|error| WindowManagerError::IpcError {
            reason: error.to_string(),
        })?
        .into_iter()
        .map(|dto| {
            let workspace = dto.into_domain();
            (workspace.id().clone(), workspace)
        })
        .collect())
}

/// Parses Hyprland's monitors JSON into monitors keyed by name, and the last one it marks focused.
fn parse_monitors(mon_json: &str) -> Result<FocusedMonitors, WindowManagerError> {
    let mut focused_monitor = None;
    let monitors = serde_json::from_str::<Vec<HyprMonitorDto>>(mon_json)
        .map_err(|error| WindowManagerError::IpcError {
            reason: error.to_string(),
        })?
        .into_iter()
        .map(|dto| {
            let (mon, focus) = dto.into_domain();
            if focus.is_focused() {
                focused_monitor = Some(mon.name().clone());
            }
            (mon.name().clone(), mon)
        })
        .collect();
    Ok((monitors, focused_monitor))
}

/// Why a request to Hyprland's sockets failed.
#[derive(Error, Debug)]
pub enum HyprError {
    /// No Hyprland session: `HYPRLAND_INSTANCE_SIGNATURE` is unset.
    #[error("Hyprland instance signature not found. Is Hyprland running?")]
    NoInstance,
    /// The socket could not be reached, written or read.
    #[error("IO error: {0}")]
    InputOutput(#[from] std::io::Error),
    /// Hyprland answered a dispatch with something other than `ok`.
    #[error("Hyprland rejected the dispatch: {reply}")]
    Rejected {
        /// What Hyprland answered.
        reply: String,
    },
}

pub(crate) trait HyprlandProvider: Send + Sync {
    /// Queries the monitors from Hyprland.
    ///
    /// # Errors
    ///
    /// Returns [`HyprError`] if the IPC communication fails.
    fn query_monitors(&self) -> Result<String, HyprError>;

    /// Queries the workspaces from Hyprland.
    ///
    /// # Errors
    ///
    /// Returns [`HyprError`] if the IPC communication fails.
    fn query_workspaces(&self) -> Result<String, HyprError>;

    /// Opens a stream to listen to Hyprland socket events.
    ///
    /// # Errors
    ///
    /// Returns [`HyprError`] if opening the event socket fails.
    fn listen_events(&self) -> Result<UnixStream, HyprError>;
}

pub(super) struct RealHyprlandProvider {
    app_env: std::sync::Arc<cranky_env::domain::AppEnvironment>,
}

impl RealHyprlandProvider {
    #[must_use]
    pub(crate) const fn new(app_env: std::sync::Arc<cranky_env::domain::AppEnvironment>) -> Self {
        Self { app_env }
    }
}

impl HyprlandProvider for RealHyprlandProvider {
    fn query_monitors(&self) -> Result<String, HyprError> {
        query_socket("j/monitors", &self.app_env)
    }

    fn query_workspaces(&self) -> Result<String, HyprError> {
        query_socket("j/workspaces", &self.app_env)
    }

    fn listen_events(&self) -> Result<UnixStream, HyprError> {
        let signature = self
            .app_env
            .hyprland_instance_signature()
            .ok_or(HyprError::NoInstance)?;
        let xdg_runtime_dir = self.app_env.xdg_runtime_dir().as_path();

        let socket_path = PathBuf::from(xdg_runtime_dir)
            .join("hypr")
            .join(signature.as_str())
            .join(".socket2.sock");

        UnixStream::connect(socket_path).map_err(HyprError::InputOutput)
    }
}

pub(super) fn query_socket(
    command: &str,
    app_env: &cranky_env::domain::AppEnvironment,
) -> Result<String, HyprError> {
    let signature = app_env
        .hyprland_instance_signature()
        .ok_or(HyprError::NoInstance)?;
    let xdg_runtime_dir = app_env.xdg_runtime_dir().as_path();

    let socket_path = PathBuf::from(xdg_runtime_dir)
        .join("hypr")
        .join(signature.as_str())
        .join(".socket.sock");

    let mut stream = UnixStream::connect(socket_path)?;
    stream.write_all(command.as_bytes())?;

    let mut response = String::new();
    stream.read_to_string(&mut response)?;

    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hypr_error_display() {
        let error = HyprError::NoInstance;
        assert_eq!(
            format!("{error}"),
            "Hyprland instance signature not found. Is Hyprland running?"
        );

        let error = HyprError::InputOutput(std::io::Error::other("test"));
        assert!(format!("{error}").contains("IO error: test"));
    }

    #[test]
    fn test_real_provider_paths() {
        let app_env = std::sync::Arc::new(cranky_env::domain::AppEnvironment::new(
            cranky_env::domain::BaseDirectories::new(cranky_env::domain::XdgDirs::new(
                cranky_env::domain::XdgStateHome::new(std::path::PathBuf::from("/")),
                cranky_env::domain::CrankyConfigDir::new(std::path::PathBuf::from(
                    "/.config/cranky",
                )),
                cranky_env::domain::XdgRuntimeDir::new(std::path::PathBuf::from("/")),
            )),
            cranky_env::domain::RustLog::new(String::new()),
            None,
        ));
        let provider = RealHyprlandProvider::new(app_env);
        // These will likely fail in test env, but we want to exercise the wrapper logic
        let _ = provider.query_monitors();
        let _ = provider.query_workspaces();
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;
    use crate::adapters::inconsistency::{StateInconsistency, find_state_inconsistencies};
    use cranky_events::signals::HyprlandState;

    impl HyprlandAdapter {
        #[must_use]
        pub(crate) fn with_provider(provider: Arc<dyn HyprlandProvider>) -> Self {
            Self { provider }
        }

        #[must_use]
        pub(crate) fn find_state_inconsistencies(state: &HyprlandState) -> Vec<StateInconsistency> {
            find_state_inconsistencies(state)
        }
    }
}
