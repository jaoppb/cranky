//! What the served watcher tells its hosts: an item that registered or left, as the signals and
//! the property change the standard interface defines. Best effort: a connection that serves no
//! watcher (host mode) has nobody to tell, so a failure is only logged.
use super::Watcher;
use crate::features::systray::domain::SystrayId;
use tracing::debug;
use zbus::Connection;
use zbus::object_server::SignalEmitter;

const WATCHER_PATH: &str = "/StatusNotifierWatcher";

/// Which announcement an item gets.
#[derive(Clone, Copy)]
enum Announcement {
    Registered,
    Unregistered,
}

impl Watcher {
    /// Emits `StatusNotifierItemRegistered` for `id`, then announces the changed item list.
    pub(crate) async fn announce_registered(conn: &Connection, id: &SystrayId) {
        Self::announce(conn, std::slice::from_ref(id), Announcement::Registered).await;
    }

    /// Emits `StatusNotifierItemUnregistered` for each of `ids`, then announces the changed item
    /// list. Does nothing for no ids.
    pub(crate) async fn announce_unregistered(conn: &Connection, ids: &[SystrayId]) {
        if !ids.is_empty() {
            Self::announce(conn, ids, Announcement::Unregistered).await;
        }
    }

    /// Emits the signal `kind` for each of `ids`, then the change of the item list, logging why
    /// it could not.
    async fn announce(conn: &Connection, ids: &[SystrayId], kind: Announcement) {
        if let Err(error) = Self::emit(conn, ids, kind).await {
            log_announce_failed(&error);
        }
    }

    /// Emits the signal `kind` for `id`.
    async fn emit_one(
        emitter: &SignalEmitter<'_>,
        id: &SystrayId,
        kind: Announcement,
    ) -> zbus::Result<()> {
        match kind {
            Announcement::Registered => {
                Self::status_notifier_item_registered(emitter, id.as_str()).await
            }
            Announcement::Unregistered => {
                Self::status_notifier_item_unregistered(emitter, id.as_str()).await
            }
        }
    }

    /// Emits `kind` for each of `ids`, then the change of the item list.
    async fn emit(conn: &Connection, ids: &[SystrayId], kind: Announcement) -> zbus::Result<()> {
        let interface = conn
            .object_server()
            .interface::<_, Self>(WATCHER_PATH)
            .await?;
        for id in ids {
            Self::emit_one(interface.signal_emitter(), id, kind).await?;
        }
        interface
            .get()
            .await
            .registered_status_notifier_items_changed(interface.signal_emitter())
            .await
    }
}

/// Logs that an announcement was not sent, out of line to keep its caller under `cognitive_complexity`.
fn log_announce_failed(error: &zbus::Error) {
    debug!("Could not announce the SNI items: {error}");
}
