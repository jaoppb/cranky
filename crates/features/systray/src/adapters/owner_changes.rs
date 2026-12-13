//! The bus's name-owner changes as the tray follows them: items whose bus name lost its owner are
//! dropped, and the watcher name changing hands to another process re-joins host mode.
use super::sni_adapter::{SniAdapter, WATCHER_NAME};
use super::tray_items::TrayItems;
use super::watcher::Watcher;
use tracing::error;
use zbus::Connection;
use zbus::fdo::{NameOwnerChangedArgs, NameOwnerChangedStream};

/// Logs that no D-Bus proxy is available, out of line to keep its caller under `cognitive_complexity`.
fn log_no_dbus_proxy() {
    error!("Failed to create DBusProxy for NameOwnerChanged monitoring");
}

/// Logs that no name owner change stream is available, out of line to keep its caller under `cognitive_complexity`.
fn log_no_name_owner_changed() {
    error!("Failed to subscribe to NameOwnerChanged");
}

/// The bus's `NameOwnerChanged` signals, or `None` after logging why they are unavailable.
async fn name_owner_changes(conn: &Connection) -> Option<NameOwnerChangedStream> {
    let Ok(proxy) = zbus::fdo::DBusProxy::new(conn).await else {
        log_no_dbus_proxy();
        return None;
    };
    let Ok(stream) = proxy.receive_name_owner_changed().await else {
        log_no_name_owner_changed();
        return None;
    };
    Some(stream)
}

/// Whether `owner` is a process other than the one at `own`: not nobody, and not this connection.
fn is_other_owner(owner: Option<&str>, own: Option<&str>) -> bool {
    owner.is_some_and(|owner| !owner.is_empty() && Some(owner) != own)
}

/// Drops every tracked item whose bus name lost its owner, and re-joins the watcher when its name
/// moves to another process, for as long as the bus reports owner changes.
pub(super) async fn follow_name_owners(adapter: SniAdapter, tray: TrayItems, conn: Connection) {
    use tokio_stream::StreamExt;
    let Some(mut stream) = name_owner_changes(&conn).await else {
        return;
    };
    while let Some(signal) = stream.next().await {
        let Ok(args) = signal.args() else {
            continue;
        };
        drop_lost_items(&tray, &conn, &args).await;
        rejoin_new_owner(&adapter, &conn, &args).await;
    }
}

/// Removes the items of a bus name that lost its owner, announcing them as unregistered.
async fn drop_lost_items(tray: &TrayItems, conn: &Connection, args: &NameOwnerChangedArgs<'_>) {
    let owner = args
        .new_owner()
        .as_ref()
        .map(zbus::names::UniqueName::as_str);
    if owner.is_none_or(str::is_empty) {
        let removed = Watcher::remove_by_destination(tray, args.name()).await;
        Watcher::announce_unregistered(conn, &removed).await;
    }
}

/// Restarts host mode against the watcher when its name moves to a process other than this one.
async fn rejoin_new_owner(
    adapter: &SniAdapter,
    conn: &Connection,
    args: &NameOwnerChangedArgs<'_>,
) {
    let owner = args
        .new_owner()
        .as_ref()
        .map(zbus::names::UniqueName::as_str);
    let own = conn.unique_name().map(|name| name.as_str());
    if args.name().as_str() == WATCHER_NAME && is_other_owner(owner, own) {
        adapter.join_watcher(conn).await;
    }
}

#[cfg(test)]
mod tests {
    use super::is_other_owner;

    #[test]
    fn test_another_process_owning_the_watcher_is_an_other_owner() {
        assert!(is_other_owner(Some(":1.9"), Some(":1.2")));
        assert!(is_other_owner(Some(":1.9"), None));
    }

    #[test]
    fn test_no_owner_and_an_empty_owner_are_not_other_owners() {
        assert!(!is_other_owner(None, Some(":1.2")));
        assert!(!is_other_owner(Some(""), Some(":1.2")));
    }

    #[test]
    fn test_this_connection_is_not_an_other_owner() {
        assert!(!is_other_owner(Some(":1.2"), Some(":1.2")));
    }
}
