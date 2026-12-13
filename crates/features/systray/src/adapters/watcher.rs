//! The `StatusNotifierWatcher` this process serves: registers items, tracks each one's signals and
//! announces arrivals and departures to the hosts.
use super::fetcher::fetch_systray_item;
use super::signal_loop::{ItemFollower, run_signal_loop, subscribe_signals};
use super::sni_proxy::StatusNotifierItemProxy;
use super::tray_items::TrayItems;
use cranky_events::state::systray::{Destination, ObjectPath, SystrayAddress, SystrayId};
use tracing::{Instrument, debug, error};
use zbus::object_server::SignalEmitter;
use zbus::{Connection, interface};

/// Which host the watcher reports as registered. Cranky is itself the host, so one is registered
/// from the start and never leaves while the watcher runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostRegistration {
    /// Cranky's own host.
    Registered,
}

pub(super) struct Watcher {
    tray: TrayItems,
    conn: Connection,
    runtime: tokio::runtime::Handle,
    host: HostRegistration,
    protocol_version: i32,
}

/// The unique bus name a message was sent from, when it carries one.
struct Sender(Option<String>);

impl From<zbus::message::Header<'_>> for Sender {
    fn from(header: zbus::message::Header<'_>) -> Self {
        Self(header.sender().map(|name| name.as_str().to_string()))
    }
}

impl Watcher {
    #[must_use]
    pub(crate) const fn new(
        tray: TrayItems,
        conn: Connection,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Self {
            tray,
            conn,
            runtime,
            host: HostRegistration::Registered,
            protocol_version: 0,
        }
    }
}

/// Where a registering item lives. `service` is either an object path on the sender's
/// connection, as most items send, or a bus name whose item sits at `/StatusNotifierItem`.
fn item_address(service: &str, sender: Sender) -> SystrayAddress {
    if service.starts_with('/') {
        let destination = sender.0.unwrap_or_else(|| service.to_string());
        SystrayAddress::new(Destination::new(destination), ObjectPath::new(service))
    } else {
        SystrayAddress::new(
            Destination::new(service),
            ObjectPath::new("/StatusNotifierItem"),
        )
    }
}

/// Tracks the item at `address`, logging instead of returning a failure: nobody awaits the task.
async fn track_logged(conn: Connection, tray: TrayItems, address: SystrayAddress) {
    if let Err(error) = Watcher::track_item(conn, tray, address).await {
        log_track_failed(&error);
    }
}

/// Logs that a host registered, out of line to keep its caller under `cognitive_complexity`.
fn log_host_registered(host: HostRegistration, service: &str) {
    debug!(?host, "Registered SNI host: {service}");
}

/// Logs that tracking an item failed, out of line to keep its caller under `cognitive_complexity`.
fn log_track_failed(error: &zbus::Error) {
    error!("Failed to track SNI item: {error}");
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) {
        debug!("Registered SNI item: {service}");
        let address = item_address(service, Sender::from(header));
        self.runtime
            .spawn(track_logged(self.conn.clone(), self.tray.clone(), address));
    }

    async fn register_status_notifier_host(
        &self,
        service: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        log_host_registered(self.host, service);
        Self::status_notifier_host_registered(&emitter).await?;
        Ok(())
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(property)]
    async fn registered_status_notifier_items(&self) -> Vec<String> {
        let items = self.tray.items().read().await;
        items.keys().map(|id| id.as_str().to_string()).collect()
    }

    #[zbus(property)]
    const fn is_status_notifier_host_registered(&self) -> bool {
        matches!(self.host, HostRegistration::Registered)
    }

    #[zbus(property)]
    const fn protocol_version(&self) -> i32 {
        self.protocol_version
    }
}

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

impl Watcher {
    /// Tracks a new status notifier item, subscribing to its signals before fetching its initial state, telling the hosts of the
    /// watcher this connection serves (if any) about it and spawning its event loop.
    ///
    /// # Errors
    ///
    /// Returns a [`zbus::Error`] if creating the proxy or establishing D-Bus tracking fails.
    pub(crate) async fn track_item(
        conn: Connection,
        tray: TrayItems,
        address: SystrayAddress,
    ) -> zbus::Result<()> {
        let span = tracing::info_span!(
            "track_item",
            dest = ?address.destination().as_str(),
            path_str = ?address.path().as_str()
        );
        Self::subscribe_fetch_follow(conn, tray, address)
            .instrument(span)
            .await
    }

    /// Subscribes to the item's signals, then fetches and publishes it, so no change between the
    /// two is lost, and spawns its event loop. An item whose subscription failed is not tracked.
    async fn subscribe_fetch_follow(
        conn: Connection,
        tray: TrayItems,
        address: SystrayAddress,
    ) -> zbus::Result<()> {
        let proxy = signal_proxy(&conn, &address).await?;
        let Some(signals) = subscribe_signals(&proxy, address.id().as_str()).await else {
            return Ok(());
        };
        let id = Self::fetch(&conn, &tray, address).await;
        Self::announce_registered(&conn, &id).await;
        let follower = ItemFollower::new(proxy, tray, id.as_str().to_owned());
        run_signal_loop(follower, signals);
        Ok(())
    }

    /// Fetches the item at `address`, stores and publishes it, and returns its id.
    async fn fetch(conn: &Connection, tray: &TrayItems, address: SystrayAddress) -> SystrayId {
        let id = address.id();
        let item = fetch_systray_item(conn, address).await;
        tray.insert_and_publish(id.clone(), item).await;
        log_following(&id);
        id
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

#[cfg(test)]
mod tests {
    use super::{Sender, item_address};

    /// The destination and object path of the address `service` registers at, sent by `sender`.
    fn registered_at(service: &str, sender: Option<&str>) -> (String, String) {
        let address = item_address(service, Sender(sender.map(str::to_string)));
        (
            address.destination().as_str().to_string(),
            address.path().as_str().to_string(),
        )
    }

    #[test]
    fn test_item_address_of_an_object_path_is_on_the_sender() {
        let expected = (":1.7".to_string(), "/org/ayatana/item".to_string());
        assert_eq!(registered_at("/org/ayatana/item", Some(":1.7")), expected);
    }

    #[test]
    fn test_item_address_of_an_object_path_without_sender_uses_the_path_as_destination() {
        let expected = ("/item".to_string(), "/item".to_string());
        assert_eq!(registered_at("/item", None), expected);
    }

    #[test]
    fn test_item_address_of_a_bus_name_is_at_the_default_path() {
        let expected = (
            "org.kde.StatusNotifierItem-42-1".to_string(),
            "/StatusNotifierItem".to_string(),
        );
        let address = registered_at("org.kde.StatusNotifierItem-42-1", Some(":1.7"));
        assert_eq!(address, expected);
    }
}
