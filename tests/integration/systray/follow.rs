//! A host that follows a cranky owner: the served watcher announces the items that register and
//! leave and the hosts that join, so a host sees them without asking again.

use super::item::ItemService;
use super::tray;
use crate::cases::{Case, case};
use crate::support::{Context, Failure, Outcome, ensure_eq, within};
use cranky::shared::config::domain::Config;
use cranky::shared::events::signals::SignalHub;
use cranky::shared::events::state::systray::SystrayId;
use std::sync::Arc;
use tokio_stream::StreamExt;

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(follow::a_host_shows_an_item_registered_after_it_joined),
        case!(follow::a_host_drops_an_item_that_left),
        case!(follow::the_watcher_announces_a_host),
        case!(follow::the_watcher_announces_items),
    ]
}

/// The standard signals of the watcher, as a client of it sees them.
#[zbus::proxy(
    interface = "org.kde.StatusNotifierWatcher",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher"
)]
pub(super) trait Announcements {
    #[zbus(signal)]
    fn status_notifier_item_registered(&self, service: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn status_notifier_item_unregistered(&self, service: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn status_notifier_host_registered(&self) -> zbus::Result<()>;

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> zbus::Result<Vec<String>>;
}

/// Whether a tray tracks an item.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tracking {
    Tracked,
    Dropped,
}

/// Waits until the tray of `hub` tracks the item `id`, or no longer does.
async fn waits_for(hub: &SignalHub, id: &SystrayId, tracking: Tracking) -> Outcome {
    let mut state = hub.systray_rx();
    within(
        "the tray to follow the item",
        state.wait_for(|state| {
            let tracked = state.items().contains_key(id);
            tracked == (tracking == Tracking::Tracked)
        }),
    )
    .await?
    .map(|_| ())
    .context("systray state channel")
}

/// A cranky owner with no items and a cranky host on it, which joined before any item.
async fn host_on_owner() -> Outcome<(Arc<SignalHub>, impl Sized)> {
    let owner_hub = Arc::new(SignalHub::new(Config::default()));
    let owner = tray::start_adapter(&owner_hub).await?;
    let host_hub = Arc::new(SignalHub::new(Config::default()));
    let host = tray::started(&host_hub).await?;
    Ok((host_hub, (owner, host)))
}

async fn a_host_shows_an_item_registered_after_it_joined() -> Outcome {
    let (host_hub, _trays) = host_on_owner().await?;
    let item = ItemService::start().await?;
    item.register().await?;
    waits_for(
        &host_hub,
        &SystrayId::new(item.tray_id()?),
        Tracking::Tracked,
    )
    .await
}

/// An end-to-end check: the host's own bus-name follower drops the item too, so the signal cases
/// below are what guard the owner's announcements.
async fn a_host_drops_an_item_that_left() -> Outcome {
    let (host_hub, _trays) = host_on_owner().await?;
    let item = ItemService::start().await?;
    let id = SystrayId::new(item.tray_id()?);
    item.register().await?;
    waits_for(&host_hub, &id, Tracking::Tracked).await?;
    item.disconnect().await?;
    waits_for(&host_hub, &id, Tracking::Dropped).await
}

/// Reads the next value of `stream`, which is what the signal carried.
async fn next_of<S: tokio_stream::Stream + Unpin>(what: &str, stream: &mut S) -> Outcome<S::Item> {
    within(what, stream.next())
        .await?
        .ok_or_else(|| Failure::new(format!("the {what} stream ended")))
}

/// Draws item list changes from `items` until the list lists `entry` as `tracking` says.
async fn list_reaches(
    items: &mut zbus::proxy::PropertyStream<'static, Vec<String>>,
    entry: &str,
    tracking: Tracking,
) -> Outcome {
    loop {
        let change = next_of("item list change", items).await?;
        let listed = change.get().await.context("the changed item list")?;
        if listed.iter().any(|item| item == entry) == (tracking == Tracking::Tracked) {
            return Ok(());
        }
    }
}

/// The announcements of the watcher, subscribed to now: its three signals and the change of the
/// item list.
struct Streams {
    items: zbus::proxy::PropertyStream<'static, Vec<String>>,
    registered: StatusNotifierItemRegisteredStream,
    unregistered: StatusNotifierItemUnregisteredStream,
    hosts: StatusNotifierHostRegisteredStream,
}

impl Streams {
    async fn subscribe() -> Outcome<Self> {
        let connection = zbus::Connection::session()
            .await
            .context("observer connection")?;
        let watcher = AnnouncementsProxy::new(&connection)
            .await
            .context("watcher proxy")?;
        Ok(Self {
            items: watcher
                .receive_registered_status_notifier_items_changed()
                .await,
            registered: watcher
                .receive_status_notifier_item_registered()
                .await
                .context("subscribe to registrations")?,
            unregistered: watcher
                .receive_status_notifier_item_unregistered()
                .await
                .context("subscribe to removals")?,
            hosts: watcher
                .receive_status_notifier_host_registered()
                .await
                .context("subscribe to hosts")?,
        })
    }

    /// Registers a host on the watcher and waits for the announcement.
    async fn expect_host_registered(&mut self) -> Outcome {
        tray::host_registered().await?;
        next_of("host registration", &mut self.hosts)
            .await
            .map(|_| ())
    }

    /// Waits for a registration and checks it names `entry`.
    async fn expect_registered(&mut self, entry: &str) -> Outcome {
        let signal = next_of("item registration", &mut self.registered).await?;
        let args = signal.args().context("registration arguments")?;
        ensure_eq("registered entry", &args.service().as_str(), &entry)?;
        self.expect_listed(entry, Tracking::Tracked).await
    }

    /// Waits until the item list reports a change after which it lists `entry` as `tracking`
    /// says. The signal and the list name an item the same way. The property cache is read when
    /// a change is handled, not when it was sent, so changes are drawn until the list agrees.
    async fn expect_listed(&mut self, entry: &str, tracking: Tracking) -> Outcome {
        within(
            "the item list to change",
            list_reaches(&mut self.items, entry, tracking),
        )
        .await?
    }

    /// Waits for a removal and checks it names `entry`.
    async fn expect_unregistered(&mut self, entry: &str) -> Outcome {
        let signal = next_of("item removal", &mut self.unregistered).await?;
        let args = signal.args().context("removal arguments")?;
        ensure_eq("unregistered entry", &args.service().as_str(), &entry)?;
        self.expect_listed(entry, Tracking::Dropped).await
    }
}

/// The owner emits `StatusNotifierHostRegistered` when a host registers, so a tray that reads
/// the flag once learns of the host that joins later.
async fn the_watcher_announces_a_host() -> Outcome {
    let owner_hub = Arc::new(SignalHub::new(Config::default()));
    let _owner = tray::start_adapter(&owner_hub).await?;
    let mut streams = Streams::subscribe().await?;
    streams.expect_host_registered().await
}

/// The owner emits the item signals itself, so a host that reads the item list once still
/// follows it, whatever else keeps its tray in step.
async fn the_watcher_announces_items() -> Outcome {
    let owner_hub = Arc::new(SignalHub::new(Config::default()));
    let _owner = tray::start_adapter(&owner_hub).await?;
    let mut streams = Streams::subscribe().await?;
    let item = ItemService::start().await?;
    let entry = item.tray_id()?;
    item.register().await?;
    streams.expect_registered(&entry).await?;
    item.disconnect().await?;
    streams.expect_unregistered(&entry).await
}
