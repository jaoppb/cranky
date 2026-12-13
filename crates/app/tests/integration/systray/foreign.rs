//! A fake `org.kde.StatusNotifierWatcher` owned by another process, as Waybar or Plasma own it:
//! it claims the name without queueing and allows no replacement.

use crate::support::{Context, Outcome, ensure_eq};
use tokio::sync::mpsc;
use zbus::object_server::{InterfaceRef, SignalEmitter};

pub(crate) const WATCHER: &str = "org.kde.StatusNotifierWatcher";
pub(crate) const PATH: &str = "/StatusNotifierWatcher";

struct Watcher {
    items: Vec<String>,
    hosts: mpsc::UnboundedSender<String>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_host(&self, service: &str) {
        // The receiver only goes away when the case is over.
        let _ = self.hosts.send(service.to_string());
    }

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.clone()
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
}

/// The foreign watcher's own connection to the private bus.
pub(crate) struct ForeignWatcher {
    connection: zbus::Connection,
    hosts: mpsc::UnboundedReceiver<String>,
}

impl ForeignWatcher {
    /// Owns the watcher name, listing `items`.
    pub(crate) async fn start(items: Vec<String>) -> Outcome<Self> {
        let (hosts_tx, hosts) = mpsc::unbounded_channel();
        let watcher = Watcher {
            items,
            hosts: hosts_tx,
        };
        let connection = zbus::connection::Builder::session()
            .name(WATCHER)
            .allow_name_replacements(false)
            .replace_existing_names(false)
            .serve_at(PATH, watcher)
            .build()
            .await
            .context("foreign watcher: connect")?;
        Ok(Self { connection, hosts })
    }

    /// Queues for the watcher name behind its owner, listing `items`: the watcher is served
    /// from the start and becomes the owner when the current one exits.
    pub(crate) async fn start_queued(items: Vec<String>) -> Outcome<Self> {
        let (hosts_tx, hosts) = mpsc::unbounded_channel();
        let watcher = Watcher {
            items,
            hosts: hosts_tx,
        };
        let connection = zbus::connection::Builder::session()
            .serve_at(PATH, watcher)
            .build()
            .await
            .context("queued watcher: connect")?;
        let reply = connection
            .request_name_with_flags(WATCHER, zbus::fdo::RequestNameFlags::empty())
            .await
            .context("queued watcher: request the name")?;
        ensure_eq(
            "queued watcher reply",
            &reply,
            &zbus::fdo::RequestNameReply::InQueue,
        )?;
        Ok(Self { connection, hosts })
    }

    async fn interface(&self) -> Outcome<InterfaceRef<Watcher>> {
        self.connection
            .object_server()
            .interface::<_, Watcher>(PATH)
            .await
            .context("foreign watcher: interface")
    }

    /// The name of the next host registered on the watcher.
    pub(crate) async fn next_host(&mut self) -> Outcome<String> {
        self.hosts.recv().await.context("the host channel closed")
    }

    /// Announces `entry` with `StatusNotifierItemRegistered` without listing it, so a host can
    /// only learn of it from the signal.
    pub(crate) async fn announce(&self, entry: &str) -> Outcome {
        let interface = self.interface().await?;
        Watcher::status_notifier_item_registered(interface.signal_emitter(), entry)
            .await
            .context("foreign watcher: emit StatusNotifierItemRegistered")
    }

    /// Unlists `entry` and announces it with `StatusNotifierItemUnregistered`.
    pub(crate) async fn withdraw(&self, entry: &str) -> Outcome {
        let interface = self.interface().await?;
        interface
            .get_mut()
            .await
            .items
            .retain(|listed| listed != entry);
        Watcher::status_notifier_item_unregistered(interface.signal_emitter(), entry)
            .await
            .context("foreign watcher: emit StatusNotifierItemUnregistered")
    }

    /// Whether this connection still owns the watcher name.
    pub(crate) async fn owns_the_name(&self) -> Outcome<bool> {
        let bus = zbus::fdo::DBusProxy::new(&self.connection)
            .await
            .context("bus proxy")?;
        let name = zbus::names::BusName::try_from(WATCHER).context("watcher name")?;
        let owner = bus.get_name_owner(name).await.context("GetNameOwner")?;
        Ok(Some(&*owner) == self.connection.unique_name().map(|unique| &**unique))
    }
}
