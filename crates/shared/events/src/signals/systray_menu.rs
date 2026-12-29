//! The hub's channel for the open tray menu.
use super::hub::SignalHub;
use crate::state::systray::SystrayMenu;
use tokio::sync::watch;

impl SignalHub {
    /// A sender that replaces the open tray menu, `None` for none.
    #[must_use]
    pub fn systray_menu_tx(&self) -> watch::Sender<Option<SystrayMenu>> {
        self.systray_menu.clone()
    }

    /// A receiver that follows the open tray menu, which the scripting engines read into
    /// `signals.systray_menu`.
    #[must_use]
    pub fn systray_menu_rx(&self) -> watch::Receiver<Option<SystrayMenu>> {
        self.systray_menu.subscribe()
    }
}
