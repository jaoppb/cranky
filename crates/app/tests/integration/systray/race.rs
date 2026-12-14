//! The watcher name and the watcher object appear together: a tray that does not get the name
//! serves nothing.
//!
//! `claim_watcher` serves the watcher before it requests the name, so a client that acts on seeing
//! the name appear is served, and it removes the watcher again when the name is queued or
//! refused. The queued and denied cases below are the deterministic guard of that design: they
//! fail when the watcher stays served after a request that did not make the tray the owner.
//!
//! There is no probe for the ordering itself (an item that registers the moment the name
//! appears). It could only fail by racing the adapter, and with the old request-then-serve
//! ordering restored it failed in 1 run of 5, so it added runtime without protection. Failing
//! every time needs a hook inside `claim_watcher` between the request and the serving, which the
//! integration tests would see only through a cargo feature compiled into production code. A
//! revert to that ordering is therefore accepted as untested.

use super::foreign::{ForeignWatcher, PATH, WATCHER};
use super::tray;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, within};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use std::sync::Arc;
use zbus::fdo::DBusProxy;
use zbus::names::BusName;

/// The case the sandbox runs on a bus that refuses the watcher name.
pub(crate) const DENIED_NAME_CASE: &str = "race::a_denied_request_serves_no_watcher";

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(race::a_queued_instance_serves_no_watcher),
        case!(race::a_denied_request_serves_no_watcher),
    ]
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
