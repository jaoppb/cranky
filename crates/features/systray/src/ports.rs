//! The tray's port: the SNI host that modules drive.
use async_trait::async_trait;
use thiserror::Error;

/// Failures of the SNI host that its callers can see.
#[derive(Error, Debug)]
pub enum SniPortError {
    /// The session bus could not be reached or the watcher object could not be served.
    #[error("Failed to start SNI watcher: {0}")]
    StartFailed(String),
    /// No D-Bus proxy could be built for the item an action targets.
    #[error("Failed to trigger action on {id}: {error}")]
    ActionFailed {
        /// The [`SystrayId`](cranky_events::state::systray::SystrayId) of the targeted item.
        id: String,
        /// The D-Bus error that prevented the proxy.
        error: String,
    },
}

/// The tray host as the app drives it: start it once, then forward actions from scripts to
/// items.
#[async_trait]
pub trait SniPort: Send + Sync {
    /// Initialize the SNI Host (and optionally the Watcher)
    async fn start(&mut self) -> Result<(), SniPortError>;

    /// Does what `request` asks of the open menu; nothing when no menu is open.
    async fn menu_request(&self, request: cranky_events::state::systray::MenuRequest);

    /// Trigger an action on a systray item (e.g. `Activate`, `SecondaryActivate`, `ContextMenu`)
    async fn trigger_action(
        &self,
        id: &cranky_events::state::systray::SystrayId,
        call: &cranky_events::state::systray::SystrayActionCall,
    ) -> Result<(), SniPortError>;
}
