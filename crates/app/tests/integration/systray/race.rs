//! The watcher name and the watcher object appear together: a client that acts on seeing the name
//! is served, and a tray that does not get the name serves nothing.

use super::foreign::{ForeignWatcher, PATH, WATCHER};
use super::item::ItemService;
use super::tray;
use crate::cases::{Case, case};
use crate::support::{Context, Failure, Outcome, ensure, within};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use std::sync::Arc;
use tokio::sync::oneshot;
use tokio_stream::StreamExt;
use zbus::fdo::DBusProxy;
use zbus::names::BusName;

/// The case the sandbox runs on a bus that refuses the watcher name.
pub(crate) const DENIED_NAME_CASE: &str = "race::a_denied_request_serves_no_watcher";

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(race::an_item_registers_the_moment_the_name_appears),
        case!(race::a_queued_instance_serves_no_watcher),
        case!(race::a_denied_request_serves_no_watcher),
    ]
}

/// Subscribes to the bus's name changes, says so on `ready`, waits for the watcher name to get
/// an owner, then registers an item at once, which is what an item does when it sees the name
/// appear.
async fn register_on_appearance(ready: oneshot::Sender<()>) -> Outcome {
    let connection = zbus::Connection::session()
        .await
        .context("observer connection")?;
    let bus = DBusProxy::new(&connection).await.context("bus proxy")?;
    let mut changes = bus
        .receive_name_owner_changed()
        .await
        .context("subscribe to name changes")?;
    let item = ItemService::start().await?;
    // The receiver only goes away when the case is over.
    let _ = ready.send(());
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

/// Runs [`register_on_appearance`] on a thread, connection and runtime of its own, so it reacts
/// while the adapter is still starting on this thread, and sends how it ended on `result`.
fn probe_on_its_own_thread(
    ready: oneshot::Sender<()>,
    result: oneshot::Sender<Outcome>,
) -> Outcome {
    std::thread::Builder::new()
        .name("race-probe".to_string())
        .spawn(move || {
            let outcome = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .context("build the probe runtime")
                .and_then(|runtime| runtime.block_on(register_on_appearance(ready)));
            // The receiver only goes away when the case is over.
            let _ = result.send(outcome);
        })
        .map(|_| ())
        .context("spawn the probe thread")
}

/// An item that registers the moment the name appears is served. The item reacts on a thread of
/// its own while the adapter starts on this one, so when the adapter requests the name before it
/// serves the watcher, the registration can reach it first and fail. It is a race, not a
/// guarantee: the queued case below is the deterministic regression guard.
async fn an_item_registers_the_moment_the_name_appears() -> Outcome {
    tray::watcher_name_free().await?;
    let (ready, subscribed) = oneshot::channel();
    let (result, registered) = oneshot::channel();
    probe_on_its_own_thread(ready, result)?;
    within("the probe to subscribe", subscribed)
        .await?
        .context("the probe ended before it subscribed")?;
    let hub = Arc::new(SignalHub::new(Config::default()));
    let _adapter = tray::started(&hub).await?;
    within("the item to register", registered)
        .await?
        .context("the probe thread")?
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

/// A tray whose request for the watcher name is refused by the bus starts anyway, as a host: no
/// connection serves the watcher and nobody owns the name.
async fn a_denied_request_serves_no_watcher() -> Outcome {
    let hub = Arc::new(SignalHub::new(Config::default()));
    let _denied = tray::started(&hub).await?;
    let connection = zbus::Connection::session()
        .await
        .context("observer connection")?;
    let name = BusName::try_from(WATCHER).context("watcher name")?;
    let owned = DBusProxy::new(&connection)
        .await
        .context("bus proxy")?
        .name_has_owner(name)
        .await
        .context("NameHasOwner")?;
    ensure(|| !owned, || format!("{WATCHER} has an owner"))?;
    let serving = within("the introspection", serving_watchers(&connection)).await??;
    ensure(
        || serving.is_empty(),
        || format!("{serving:?} serve the watcher the bus refused"),
    )
}
