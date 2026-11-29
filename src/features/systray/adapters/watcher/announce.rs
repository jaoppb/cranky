//! What the served watcher tells its hosts: an item that registered or left, as the signals and
//! the property change the standard interface defines.
use super::Watcher;
use crate::features::systray::domain::SystrayId;
use zbus::Connection;

const WATCHER_PATH: &str = "/StatusNotifierWatcher";

impl Watcher {
    /// Emits `StatusNotifierItemRegistered` for `id`, then announces the changed item list.
    ///
    /// # Errors
    ///
    /// Returns a [`zbus::Error`] if this connection does not serve the watcher or emitting fails.
    pub(crate) async fn announce_registered(conn: &Connection, id: &SystrayId) -> zbus::Result<()> {
        let interface = conn
            .object_server()
            .interface::<_, Self>(WATCHER_PATH)
            .await?;
        Self::status_notifier_item_registered(interface.signal_emitter(), id.as_str()).await?;
        interface
            .get()
            .await
            .registered_status_notifier_items_changed(interface.signal_emitter())
            .await
    }

    /// Emits `StatusNotifierItemUnregistered` for each of `ids`, then announces the changed item
    /// list.
    ///
    /// # Errors
    ///
    /// Returns a [`zbus::Error`] if this connection does not serve the watcher or emitting fails.
    pub(crate) async fn announce_unregistered(
        conn: &Connection,
        ids: &[SystrayId],
    ) -> zbus::Result<()> {
        let interface = conn
            .object_server()
            .interface::<_, Self>(WATCHER_PATH)
            .await?;
        for id in ids {
            Self::status_notifier_item_unregistered(interface.signal_emitter(), id.as_str())
                .await?;
        }
        interface
            .get()
            .await
            .registered_status_notifier_items_changed(interface.signal_emitter())
            .await
    }
}
