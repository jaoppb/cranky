//! Who owns the watcher name: a tray that starts next to an owner queues behind it instead of
//! taking the name, and takes it over once the owner exits.

use super::foreign::{ForeignWatcher, WATCHER};
use super::item::ItemService;
use super::tray;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq, within};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::state::systray::SystrayId;
use cranky_systray::adapters::SniAdapter;
use std::sync::Arc;
use std::time::Duration;
use zbus::fdo::RequestNameReply;

/// How often an item tries to register while the name has no watcher to serve it yet.
const RETRY: Duration = Duration::from_millis(50);

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(takeover::a_second_instance_does_not_steal_the_name),
        case!(takeover::a_replacement_request_does_not_take_the_name),
        case!(takeover::an_owner_that_loses_the_name_stops_serving_the_watcher),
        case!(takeover::a_queued_instance_becomes_the_watcher_when_the_owner_exits),
        case!(takeover::a_tray_follows_the_watcher_to_its_next_owner),
    ]
}

/// The unique bus name that owns the watcher name now.
async fn watcher_owner() -> Outcome<String> {
    let connection = zbus::Connection::session()
        .await
        .context("observer connection")?;
    let bus = zbus::fdo::DBusProxy::new(&connection)
        .await
        .context("bus proxy")?;
    let name = zbus::names::BusName::try_from(WATCHER).context("watcher name")?;
    let owner = bus.get_name_owner(name).await.context("GetNameOwner")?;
    Ok(owner.to_string())
}

/// Waits until the tray of `hub` tracks the item `id`.
async fn tracks(hub: &SignalHub, id: &SystrayId) -> Outcome {
    let mut state = hub.systray_rx();
    within(
        "the tray to track the item",
        state.wait_for(|state| state.items().contains_key(id)),
    )
    .await?
    .map(|_| ())
    .context("systray state channel")
}

/// Registers the item again and again until a watcher serves the call, with no deadline of its
/// own: callers bound it with `within`.
async fn register_when_served(item: &ItemService) {
    while item.register().await.is_err() {
        tokio::time::sleep(RETRY).await;
    }
}

/// Registers a new item and waits until the tray of `hub` tracks it. The item leaves the bus,
/// and the tray, when the service is dropped.
async fn registered_in(hub: &SignalHub) -> Outcome<(ItemService, SystrayId)> {
    let item = ItemService::start().await?;
    let id = SystrayId::new(item.tray_id()?);
    item.register().await?;
    tracks(hub, &id).await?;
    Ok((item, id))
}

/// The second instance starts as a host on the first one's tray, and an item that registers
/// afterwards still reaches the first, which stays the watcher.
async fn a_second_instance_does_not_steal_the_name() -> Outcome {
    let first_hub = Arc::new(SignalHub::new(Config::default()));
    let _first = tray::start_adapter(&first_hub).await?;
    let owner = watcher_owner().await?;
    let (_before_item, before) = registered_in(&first_hub).await?;
    let second_hub = Arc::new(SignalHub::new(Config::default()));
    let _second = tray::started(&second_hub).await?;
    tracks(&second_hub, &before).await?;
    ensure_eq(
        "owner after the second start",
        &watcher_owner().await?,
        &owner,
    )?;
    registered_in(&first_hub).await.map(|_| ())
}

/// Registers an item once a watcher serves the call, and waits until the tray of `hub` tracks it.
async fn registered_when_served(hub: &SignalHub) -> Outcome {
    let item = ItemService::start().await?;
    let id = SystrayId::new(item.tray_id()?);
    within(
        "the queued instance to serve the watcher",
        register_when_served(&item),
    )
    .await?;
    tracks(hub, &id).await
}

/// The queued tray shows the owner's items while it waits, then serves the watcher once the
/// owner leaves: an item that registers then is tracked.
async fn a_queued_instance_becomes_the_watcher_when_the_owner_exits() -> Outcome {
    tray::watcher_name_free().await?;
    let listed = ItemService::start().await?;
    let entry = listed.tray_id()?;
    let owner = ForeignWatcher::start(vec![entry.clone()]).await?;
    let hub = Arc::new(SignalHub::new(Config::default()));
    let _queued = tray::started(&hub).await?;
    tracks(&hub, &SystrayId::new(entry)).await?;
    drop(owner);
    registered_when_served(&hub).await
}

/// Waits until the tray of `hub` no longer tracks the item `id`.
async fn forgets(hub: &SignalHub, id: &SystrayId) -> Outcome {
    let mut state = hub.systray_rx();
    within(
        "the tray to drop the item",
        state.wait_for(|state| !state.items().contains_key(id)),
    )
    .await?
    .map(|_| ())
    .context("systray state channel")
}

/// Two watchers, the first the owner and the second queued behind it, each listing the entry of
/// an item that lives as long as the returned services.
async fn two_watchers() -> Outcome<(ForeignWatcher, ForeignWatcher, [ItemService; 2])> {
    let items = [ItemService::start().await?, ItemService::start().await?];
    let first = ForeignWatcher::start(vec![items[0].tray_id()?]).await?;
    let second = ForeignWatcher::start_queued(vec![items[1].tray_id()?]).await?;
    Ok((first, second, items))
}

/// The tray queued behind a second watcher registers on it when it becomes the owner, tracks its
/// items and drops those of the first owner.
async fn a_tray_follows_the_watcher_to_its_next_owner() -> Outcome {
    tray::watcher_name_free().await?;
    let (owner, mut next, items) = two_watchers().await?;
    let [first, second] = items.each_ref().map(super::item::ItemService::tray_id);
    let (first, second) = (SystrayId::new(first?), SystrayId::new(second?));
    let hub = Arc::new(SignalHub::new(Config::default()));
    let _tray = tray::started(&hub).await?;
    tracks(&hub, &first).await?;
    drop(owner);
    within("the tray to register on the next owner", next.next_host()).await??;
    tracks(&hub, &second).await?;
    forgets(&hub, &first).await
}

/// A connection that asks for the name with `REPLACE_EXISTING` is queued, and the owner keeps the
/// name: the owner does not allow replacement. A request that took the name would fail the case,
/// so it fails when the tray starts to allow replacement.
async fn a_replacement_request_does_not_take_the_name() -> Outcome {
    let hub = Arc::new(SignalHub::new(Config::default()));
    let _owner = tray::start_adapter(&hub).await?;
    let owner = watcher_owner().await?;
    let challenger = zbus::Connection::session()
        .await
        .context("challenger connection")?;
    let reply = challenger
        .request_name_with_flags(WATCHER, zbus::fdo::RequestNameFlags::REPLACE_EXISTING)
        .await
        .context("challenger: request the name")?;
    ensure_eq(
        "reply to the replacement",
        &reply,
        &RequestNameReply::InQueue,
    )?;
    ensure_eq("owner after the request", &watcher_owner().await?, &owner)
}

/// Whether `service` still serves the watcher at its path: a call to it is answered.
async fn serves_the_watcher(connection: &zbus::Connection, service: &str) -> bool {
    connection
        .call_method(
            Some(service),
            "/StatusNotifierWatcher",
            Some(WATCHER),
            "RegisterStatusNotifierHost",
            &("org.kde.StatusNotifierHost-probe",),
        )
        .await
        .is_ok()
}

/// Waits until `service` no longer serves the watcher, with no deadline of its own: callers
/// bound it with `within`.
async fn stops_serving(connection: &zbus::Connection, service: &str) {
    while serves_the_watcher(connection, service).await {
        tokio::time::sleep(RETRY).await;
    }
}

/// An owner that releases the name, which hands it to the watcher queued behind it: it removes its
/// own watcher object, which only the `NameLost` it gets does, and registers a host on the new
/// owner.
async fn an_owner_that_loses_the_name_stops_serving_the_watcher() -> Outcome {
    let (adapter, connection) = started_on_a_connection().await?;
    let unique = connection
        .unique_name()
        .context("owner unique name")?
        .to_string();
    let mut heir = ForeignWatcher::start_queued(Vec::new()).await?;
    let released = connection
        .release_name(WATCHER)
        .await
        .context("release the name")?;
    ensure(
        || released,
        || "the owner did not hold the name".to_string(),
    )?;
    let serving = stops_serving(&connection, &unique);
    within("the owner to stop serving", serving).await?;
    within("the owner to register as a host", heir.next_host()).await??;
    drop(adapter);
    Ok(())
}

/// A tray that owns the watcher name on a connection of its own, which the case keeps.
async fn started_on_a_connection() -> Outcome<(SniAdapter, zbus::Connection)> {
    tray::watcher_name_free().await?;
    let connection = zbus::Connection::session()
        .await
        .context("owner connection")?;
    let adapter = SniAdapter::new(Arc::new(SignalHub::new(Config::default())));
    adapter
        .start_on(connection.clone())
        .await
        .context("start on the connection")?;
    Ok((adapter, connection))
}
