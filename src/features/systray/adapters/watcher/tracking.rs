use super::Watcher;
use crate::features::systray::adapters::fetcher::fetch_systray_item;
use crate::features::systray::adapters::signal_loop::run_signal_loop;
use crate::features::systray::adapters::sni_proxy::StatusNotifierItemProxy;
use crate::features::systray::adapters::tray_items::TrayItems;
use crate::features::systray::domain::{SystrayAddress, SystrayId};
use tracing::Instrument;
use zbus::Connection;

impl Watcher {
    /// Tracks a new status notifier item, fetching its initial state and spawning its event loop.
    ///
    /// # Errors
    ///
    /// Returns a [`zbus::Error`] if creating the proxy or establishing D-Bus tracking fails.
    pub(crate) async fn track_item(
        conn: Connection,
        tray: TrayItems,
        address: SystrayAddress,
    ) -> zbus::Result<()> {
        let span = item_span(&address);
        async {
            let (proxy, id) = Self::fetch(&conn, &tray, address).await?;
            run_signal_loop(proxy, tray, id.as_str().to_owned()).await;
            Ok(())
        }
        .instrument(span)
        .await
    }

    /// Tracks an item that registered on the watcher this process serves, and tells the hosts of
    /// that watcher about it once it is tracked.
    ///
    /// # Errors
    ///
    /// Returns a [`zbus::Error`] if creating the proxy or establishing D-Bus tracking fails.
    pub(super) async fn track_announced_item(
        conn: Connection,
        tray: TrayItems,
        address: SystrayAddress,
    ) -> zbus::Result<()> {
        let span = item_span(&address);
        async {
            let (proxy, id) = Self::fetch(&conn, &tray, address).await?;
            announce_logged(&conn, &id).await;
            run_signal_loop(proxy, tray, id.as_str().to_owned()).await;
            Ok(())
        }
        .instrument(span)
        .await
    }

    /// Fetches the item at `address`, stores and publishes it, and returns the proxy for its
    /// signals with its id.
    async fn fetch(
        conn: &Connection,
        tray: &TrayItems,
        address: SystrayAddress,
    ) -> zbus::Result<(StatusNotifierItemProxy<'static>, SystrayId)> {
        let id = address.id();
        let proxy = signal_proxy(conn, &address).await?;
        let item = fetch_systray_item(conn, address).await;
        tray.insert_and_publish(id.clone(), item).await;
        log_following(&id);
        Ok((proxy, id))
    }

    /// Drops every tracked item the bus name `destination` serves and returns their ids.
    pub(crate) async fn remove_by_destination(
        tray: &TrayItems,
        destination: &str,
    ) -> Vec<SystrayId> {
        let keys_to_remove = ids_at(tray, destination).await;
        if keys_to_remove.is_empty() {
            return keys_to_remove;
        }
        let mut lock = tray.items().write().await;
        for key in &keys_to_remove {
            log_removing(key, destination);
            lock.remove(key);
        }
        drop(lock);
        tray.publish().await;
        keys_to_remove
    }
}

/// The span of the task that follows the item at `address`.
fn item_span(address: &SystrayAddress) -> tracing::Span {
    tracing::info_span!(
        "track_item",
        dest = ?address.destination().as_str(),
        path_str = ?address.path().as_str()
    )
}

/// Announces the registered item `id`, logging instead of returning a failure: a watcher that is
/// no longer served has nobody to tell.
async fn announce_logged(conn: &Connection, id: &SystrayId) {
    if let Err(error) = Watcher::announce_registered(conn, id).await {
        log_announce_failed(&error);
    }
}

/// Logs that announcing an item to the watcher's hosts failed, out of line to keep its caller
/// under `cognitive_complexity`.
fn log_announce_failed(error: &zbus::Error) {
    tracing::debug!("Could not announce the SNI item: {error}");
}

/// A proxy on the item's `org.kde.StatusNotifierItem` interface, for its signals.
async fn signal_proxy(
    conn: &Connection,
    address: &SystrayAddress,
) -> zbus::Result<StatusNotifierItemProxy<'static>> {
    StatusNotifierItemProxy::builder(conn)
        .destination(address.destination().as_str().to_owned())
        .path(address.path().as_str().to_owned())
        .build()
        .await
}

/// The ids of every tracked item the bus name `destination` serves.
async fn ids_at(tray: &TrayItems, destination: &str) -> Vec<SystrayId> {
    let lock = tray.items().read().await;
    lock.iter()
        .filter(|(_, item)| item.destination().as_str() == destination)
        .map(|(id, _)| id.clone())
        .collect()
}

/// Logs that an item is now followed, out of line to keep its caller under `cognitive_complexity`.
fn log_following(id: &SystrayId) {
    tracing::debug!("Setting up SNI signal streams for {}", id.as_str());
}

/// Logs that an item is being removed, out of line to keep its caller under `cognitive_complexity`.
fn log_removing(key: &SystrayId, destination: &str) {
    tracing::debug!(
        "Removing SNI systray item {} because D-Bus name {destination} disconnected",
        key.as_str()
    );
}
