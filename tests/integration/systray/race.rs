//! The watcher name and the watcher object appear together: a client that acts on seeing the name
//! is served, and a tray that does not get the name serves nothing.

use super::foreign::{ForeignWatcher, PATH, WATCHER};
use super::item::ItemService;
use super::tray;
use crate::cases::{Case, case};
use crate::support::{Context, Failure, Outcome, ensure, within};
use cranky::shared::config::domain::Config;
use cranky::shared::events::signals::SignalHub;
use std::sync::Arc;
use tokio_stream::StreamExt;
use zbus::fdo::DBusProxy;
use zbus::names::BusName;

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(race::an_item_registers_the_moment_the_name_appears),
        case!(race::a_queued_instance_serves_no_watcher),
    ]
}

/// Waits for the watcher name to get an owner, then registers `item` at once, which is what an
/// item does when it sees the name appear.
async fn register_on_appearance(
    mut changes: zbus::fdo::NameOwnerChangedStream,
    item: ItemService,
) -> Outcome {
    while let Some(change) = changes.next().await {
        let args = change.args().context("NameOwnerChanged arguments")?;
        if args.name().as_str() == WATCHER && args.new_owner().is_some() {
            return item.register().await;
        }
    }
    Err(Failure::new(
        "the name owner stream ended before the watcher name appeared",
    ))
}

/// An item that registers the moment the name appears is served. A contract check: on the
/// single-thread runtime of a case it cannot reproduce the old ordering, so the queued case below
/// is the one that fails on a regression.
async fn an_item_registers_the_moment_the_name_appears() -> Outcome {
    tray::watcher_name_free().await?;
    let connection = zbus::Connection::session()
        .await
        .context("observer connection")?;
    let bus = DBusProxy::new(&connection).await.context("bus proxy")?;
    let changes = bus
        .receive_name_owner_changed()
        .await
        .context("subscribe to name changes")?;
    let item = ItemService::start().await?;
    let probe = tokio::spawn(register_on_appearance(changes, item));
    let hub = Arc::new(SignalHub::new(Config::default()));
    let _adapter = tray::started(&hub).await?;
    within("the item to register", probe)
        .await?
        .context("the probe task")?
}

/// The unique names on the bus that answer an introspection of the watcher path with the watcher
/// interface.
async fn serving_watchers(connection: &zbus::Connection) -> Outcome<Vec<String>> {
    let bus = DBusProxy::new(connection).await.context("bus proxy")?;
    let mut serving = Vec::new();
    let own = connection.unique_name().map(ToString::to_string);
    for name in bus.list_names().await.context("ListNames")? {
        if !name.starts_with(':') || own.as_deref() == Some(name.as_str()) {
            continue;
        }
        let call = connection.call_method(
            Some(name.as_str()),
            PATH,
            Some("org.freedesktop.DBus.Introspectable"),
            "Introspect",
            &(),
        );
        let reply = within(&format!("{name} to answer"), call).await;
        let Ok(Ok(reply)) = reply else { continue };
        let xml: String = reply.body().deserialize().context("introspection")?;
        if xml.contains(WATCHER) {
            serving.push(name.to_string());
        }
    }
    Ok(serving)
}

/// A tray queued behind another owner removes the watcher it served for the request: the foreign
/// owner is the only connection that serves it.
async fn a_queued_instance_serves_no_watcher() -> Outcome {
    tray::watcher_name_free().await?;
    let _owner = ForeignWatcher::start(Vec::new()).await?;
    let hub = Arc::new(SignalHub::new(Config::default()));
    let _queued = tray::started(&hub).await?;
    let connection = zbus::Connection::session()
        .await
        .context("observer connection")?;
    let name = BusName::try_from(WATCHER).context("watcher name")?;
    let owner = DBusProxy::new(&connection)
        .await
        .context("bus proxy")?
        .get_name_owner(name)
        .await
        .context("GetNameOwner")?;
    let serving = within("the introspection", serving_watchers(&connection)).await??;
    ensure(
        || serving == [owner.to_string()],
        || format!("{serving:?} serve the watcher, but only {owner} owns the name"),
    )
}
