//! Host mode: shows the tray of a `StatusNotifierWatcher` that another process owns.
//!
//! The host registers itself on that watcher, tracks the items it lists and follows the items it
//! announces and withdraws. The entry point is [`HostMode::start`]; dropping the handle stops
//! it (clones of the adapter share one handle, so the last drop does), so a caller that wins the watcher name takes over by dropping it. The items already
//! tracked stay tracked.
mod entry;
mod proxy;

use super::tray_items::TrayItems;
use super::watcher::Watcher;
use entry::entry_address;
use proxy::{
    StatusNotifierItemRegisteredStream, StatusNotifierItemUnregisteredStream,
    StatusNotifierWatcherProxy,
};
use tokio::task::JoinHandle;
use tokio_stream::StreamExt;
use tracing::{error, info};
use zbus::Connection;

/// A running host on another process's watcher; stops when dropped.
#[derive(Debug)]
pub(super) struct HostMode {
    task: JoinHandle<()>,
}

impl HostMode {
    /// Starts following the watcher that owns `org.kde.StatusNotifierWatcher` on `conn`, in a
    /// task of its own on the current runtime. Failures are logged, not returned.
    pub(super) fn start(conn: Connection, tray: TrayItems) -> Self {
        Self {
            task: tokio::spawn(Host { conn, tray }.run()),
        }
    }
}

impl Drop for HostMode {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// What the watcher announced about one item.
enum Change {
    Registered(String),
    Unregistered(String),
}

/// The tray a host fills and the connection it reaches the items on.
struct Host {
    conn: Connection,
    tray: TrayItems,
}

impl Host {
    /// Runs the host until the watcher's signals end, logging why it stopped early.
    async fn run(self) {
        if let Err(error) = self.join().await {
            log_host_failed(&error);
        }
    }

    /// Registers on the watcher, tracks its items and follows its changes. Subscribes before
    /// reading the list, so no item announced in between is missed.
    async fn join(&self) -> zbus::Result<()> {
        let watcher = StatusNotifierWatcherProxy::new(&self.conn).await?;
        let registered = watcher.receive_status_notifier_item_registered().await?;
        let unregistered = watcher.receive_status_notifier_item_unregistered().await?;
        self.register(&watcher).await?;
        self.track_all(&watcher).await?;
        self.follow(registered, unregistered).await;
        Ok(())
    }

    /// Tracks every item the watcher lists.
    async fn track_all(&self, watcher: &StatusNotifierWatcherProxy<'_>) -> zbus::Result<()> {
        for entry in watcher.registered_status_notifier_items().await? {
            self.track(&entry).await;
        }
        Ok(())
    }

    /// Owns a host name on the bus and registers it on the watcher.
    async fn register(&self, watcher: &StatusNotifierWatcherProxy<'_>) -> zbus::Result<()> {
        let name = format!("org.kde.StatusNotifierHost-{}", std::process::id());
        self.conn.request_name(name.as_str()).await?;
        watcher.register_status_notifier_host(&name).await?;
        log_registered(&name);
        Ok(())
    }

    /// Applies the watcher's item announcements until its signals end.
    async fn follow(
        &self,
        registered: StatusNotifierItemRegisteredStream,
        unregistered: StatusNotifierItemUnregisteredStream,
    ) {
        let registered = registered.filter_map(|signal| {
            let args = signal.args().ok()?;
            Some(Change::Registered(args.service().clone()))
        });
        let unregistered = unregistered.filter_map(|signal| {
            let args = signal.args().ok()?;
            Some(Change::Unregistered(args.service().clone()))
        });
        let mut changes = registered.merge(unregistered);
        while let Some(change) = changes.next().await {
            match change {
                Change::Registered(entry) => self.track(&entry).await,
                Change::Unregistered(entry) => self.untrack(&entry).await,
            }
        }
    }

    /// Tracks the item `entry` names, unless it is tracked already. Callers await it one entry at
    /// a time on purpose: the order is what keeps the check against tracking an item twice safe.
    async fn track(&self, entry: &str) {
        let Some(address) = entry_address(entry) else {
            log_bad_entry(entry);
            return;
        };
        if self.tray.items().read().await.contains_key(&address.id()) {
            return;
        }
        if let Err(error) = Watcher::track_item(self.conn.clone(), self.tray.clone(), address).await
        {
            log_track_failed(entry, &error);
        }
    }

    /// Drops the item `entry` names.
    async fn untrack(&self, entry: &str) {
        let Some(address) = entry_address(entry) else {
            log_bad_entry(entry);
            return;
        };
        self.tray.remove_and_publish(&address.id()).await;
    }
}

/// Logs the host name registered on the watcher, out of line to keep its caller under `cognitive_complexity`.
fn log_registered(name: &str) {
    info!("Registered {name} as a host on the existing StatusNotifierWatcher");
}

/// Logs why host mode stopped, out of line to keep its caller under `cognitive_complexity`.
fn log_host_failed(error: &zbus::Error) {
    error!("Systray host mode failed: {error}");
}

/// Logs a watcher entry that names no bus name, out of line to keep its caller under `cognitive_complexity`.
fn log_bad_entry(entry: &str) {
    error!("Ignoring the watcher's systray item entry {entry:?}: it names no bus name");
}

/// Logs an item that could not be tracked, out of line to keep its caller under `cognitive_complexity`.
fn log_track_failed(entry: &str, error: &zbus::Error) {
    error!("Failed to track SNI item {entry}: {error}");
}
