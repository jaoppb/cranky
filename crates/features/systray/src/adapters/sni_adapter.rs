//! The tray's SNI host on the session bus: starts the host or claims the `StatusNotifierWatcher`,
//! follows the bus's name-owner changes, and routes actions back to the item they target.
use super::action_invoker::invoke_action;
use super::host::HostMode;
use super::menu_controller::MenuController;
use super::owner_changes::follow_name_owners;
use super::sni_menu::Target;
use super::tray_items::TrayItems;
use super::watcher::Watcher;
use crate::ports::{SniPort, SniPortError};
use async_trait::async_trait;
use cranky_events::signals::SignalHub;
use cranky_events::state::systray::{
    MenuRequest, SystrayActionCall, SystrayActionName, SystrayId, SystrayItem, SystrayState,
};
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::{RwLock, watch};
use tokio_stream::{Stream, StreamExt};
use tracing::{Instrument, debug, error, info, warn};
use zbus::Connection;
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};

/// The tray's SNI host on the session bus, which also becomes the `StatusNotifierWatcher` when no
/// other process holds that name.
///
/// Cloning shares the connection and the item registry, so every clone routes actions to the same
/// items.
#[derive(Debug, Clone)]
pub struct SniAdapter {
    tray: TrayItems,
    pub(super) menus: MenuController,
    conn: Arc<tokio::sync::Mutex<Option<Connection>>>,
    host: Arc<tokio::sync::Mutex<Option<HostMode>>>,
}

impl SniAdapter {
    /// Creates a host with no connection and no items; nothing touches D-Bus until
    /// [`SniPort::start`] runs.
    #[must_use]
    pub fn new(hub: Arc<SignalHub>) -> Self {
        Self {
            menus: MenuController::new(Arc::clone(&hub)),
            tray: TrayItems::new(Arc::new(RwLock::new(BTreeMap::new())), hub),
            conn: Arc::new(tokio::sync::Mutex::new(None)),
            host: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }
}

#[async_trait]
impl SniPort for SniAdapter {
    async fn start(&mut self) -> Result<(), SniPortError> {
        let conn = session().await?;
        self.start_on(conn).await
    }

    async fn menu_request(&self, request: MenuRequest) {
        self.menus.request(request);
    }

    async fn trigger_action(
        &self,
        id: &SystrayId,
        call: &SystrayActionCall,
    ) -> Result<(), SniPortError> {
        let action = call.name();
        let pos = call.position();
        self.route_action(id, call)
            .instrument(tracing::info_span!("trigger_action", ?id, ?action, ?pos))
            .await
    }
}

impl SniAdapter {
    /// Starts on `conn` instead of a new session bus connection, which stays the caller's to
    /// use: the same as [`SniPort::start`] otherwise.
    ///
    /// # Errors
    ///
    /// [`SniPortError::StartFailed`] when the bus refuses a request this start depends on.
    pub async fn start_on(&self, conn: Connection) -> Result<(), SniPortError> {
        tokio::spawn(follow_name_owners(
            self.clone(),
            self.tray.clone(),
            conn.clone(),
        ));
        self.claim_watcher(&conn).await?;
        *self.conn.lock().await = Some(conn);
        Ok(())
    }

    /// Carries out `call` on `target`: `"Menu"` opens its published menu, every other name is a
    /// call on the item itself.
    async fn dispatch(&self, target: Target, call: &SystrayActionCall) {
        if *call.name() == SystrayActionName::Menu {
            self.open_menu(target, call);
        } else {
            invoke_action(&target.proxy, &target.item, call).await;
        }
    }

    pub(super) fn items_rx(&self) -> watch::Receiver<SystrayState> {
        self.tray.subscribe()
    }

    /// The connection, when started, and the item `id`, when tracked.
    async fn lookup(&self, id: &SystrayId) -> (Option<Connection>, Option<SystrayItem>) {
        let lock = self.conn.lock().await;
        let items_lock = self.tray.items().read().await;
        (lock.clone(), items_lock.get(id).cloned())
    }

    async fn route_action(
        &self,
        id: &SystrayId,
        call: &SystrayActionCall,
    ) -> Result<(), SniPortError> {
        let (conn_opt, item_opt) = self.lookup(id).await;
        if let (Some(conn), Some(item)) = (conn_opt.as_ref(), item_opt.as_ref()) {
            log_routing(id, item, call);
            let proxy = item_proxy(conn, item, id).await?;
            let target = Target {
                conn: conn.clone(),
                proxy,
                item: item.clone(),
            };
            self.dispatch(target, call).await;
            return Ok(());
        }
        if conn_opt.is_none() {
            log_no_connection(id, call);
        }
        if item_opt.is_none() {
            log_unknown_item(id, call);
        }
        Ok(())
    }
}

fn proxy_failed(id: &SystrayId, error: &zbus::Error) -> SniPortError {
    error!(
        "trigger_action: Failed to create D-Bus proxy for {}: {error}",
        id.as_str()
    );
    SniPortError::ActionFailed {
        id: id.as_str().to_string(),
        error: error.to_string(),
    }
}

/// Logs the action call routed to an item, out of line to keep its caller under `cognitive_complexity`.
fn log_routing(id: &SystrayId, item: &SystrayItem, call: &SystrayActionCall) {
    let pos = call.position();
    debug!(
        "trigger_action: Systray item found [id={}, dest={}, path={}, item_is_menu={}], routing action '{}' at pos {pos:?}",
        id.as_str(),
        item.destination().as_str(),
        item.path().as_str(),
        bool::from(item.item_is_menu()),
        call.name().as_str()
    );
}

/// Logs that an action call found no connection, out of line to keep its caller under `cognitive_complexity`.
fn log_no_connection(id: &SystrayId, call: &SystrayActionCall) {
    error!(
        "trigger_action: No D-Bus connection available when trying to trigger action '{}' on {}",
        call.name().as_str(),
        id.as_str()
    );
}

/// Logs that an action call named an unknown item, out of line to keep its caller under `cognitive_complexity`.
fn log_unknown_item(id: &SystrayId, call: &SystrayActionCall) {
    error!(
        "trigger_action: Systray item ID '{}' not found in registry when trying to trigger action '{}'",
        id.as_str(),
        call.name().as_str()
    );
}

/// The session bus connection the tray talks over.
async fn session() -> Result<Connection, SniPortError> {
    Connection::session()
        .await
        .map_err(|error| start_failed(&error))
}

/// A D-Bus failure while starting, as [`SniPortError::StartFailed`].
fn start_failed(error: &zbus::Error) -> SniPortError {
    SniPortError::StartFailed(error.to_string())
}

/// A proxy on the item's `org.kde.StatusNotifierItem` interface; a failure is logged and becomes
/// [`SniPortError::ActionFailed`].
async fn item_proxy(
    conn: &Connection,
    item: &SystrayItem,
    id: &SystrayId,
) -> Result<zbus::Proxy<'static>, SniPortError> {
    zbus::Proxy::new(
        conn,
        item.destination().as_str().to_string(),
        item.path().as_str().to_string(),
        "org.kde.StatusNotifierItem",
    )
    .await
    .map_err(|error: zbus::Error| proxy_failed(id, &error))
}

pub(super) const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

/// A change in who owns the watcher name, as the bus tells this connection.
#[derive(Debug, PartialEq, Eq)]
enum NameEvent {
    Acquired,
    Lost,
}

/// `event` when `name` is the watcher name, and `None` for any other name this connection
/// acquires or loses.
fn watcher_event(name: &str, event: NameEvent) -> Option<NameEvent> {
    (name == WATCHER_NAME).then_some(event)
}

/// The bus's `NameAcquired` and `NameLost` signals for the watcher name, subscribed to now.
async fn name_events(
    bus: &DBusProxy<'_>,
) -> zbus::Result<impl Stream<Item = NameEvent> + Unpin + Send + use<>> {
    let acquired = bus.receive_name_acquired().await?.filter_map(|signal| {
        let args = signal.args().ok()?;
        watcher_event(args.name().as_str(), NameEvent::Acquired)
    });
    let lost = bus.receive_name_lost().await?.filter_map(|signal| {
        let args = signal.args().ok()?;
        watcher_event(args.name().as_str(), NameEvent::Lost)
    });
    Ok(acquired.merge(lost))
}

impl SniAdapter {
    /// Requests the watcher name in the bus's queue: no replacing the owner, no allowing to be
    /// replaced, no giving up when it is taken. The watcher is served before the request, so a
    /// client that sees the name appear can register at once; it is removed again when the name
    /// is taken or refused, and the owner's tray is shown until the name is handed over.
    pub(super) async fn claim_watcher(&self, conn: &Connection) -> Result<(), SniPortError> {
        let bus = DBusProxy::new(conn)
            .await
            .map_err(|error| start_failed(&error))?;
        // Subscribed before the request, so the signal that follows it is not missed.
        let events = name_events(&bus)
            .await
            .map_err(|error| start_failed(&error))?;
        self.serve_watcher(conn).await?;
        match self.request_watcher_name(conn).await {
            Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
            // `Exists` only answers a request with `DO_NOT_QUEUE`, which this one never sets; it
            // is treated as queued to be safe.
            Ok(RequestNameReply::InQueue | RequestNameReply::Exists) => {
                self.fall_back(conn).await;
            }
            // A bus that denies the name (its policy refuses `own`) can never hand it over, so
            // the tray is shown as a host and the start still succeeds.
            Err(error) => {
                log_request_failed(&error);
                self.fall_back(conn).await;
            }
        }
        tokio::spawn(self.clone().follow_name(conn.clone(), events));
        Ok(())
    }

    /// Requests the watcher name in the bus's queue.
    async fn request_watcher_name(&self, conn: &Connection) -> zbus::Result<RequestNameReply> {
        conn.request_name_with_flags(WATCHER_NAME, RequestNameFlags::empty())
            .await
    }

    /// Takes over or falls back as the bus hands the name over or takes it away, for as long as it
    /// reports such changes.
    async fn follow_name(
        self,
        conn: Connection,
        mut events: impl Stream<Item = NameEvent> + Unpin,
    ) {
        while let Some(event) = events.next().await {
            match event {
                NameEvent::Acquired => self.take_over(&conn).await,
                NameEvent::Lost => self.fall_back(&conn).await,
            }
        }
    }

    /// Serves the watcher now that the name is ours, which ends host mode.
    async fn take_over(&self, conn: &Connection) {
        if let Err(error) = self.serve_watcher(conn).await {
            log_take_over_failed(&error);
            return;
        }
        log_watcher_claimed();
        *self.host.lock().await = None;
    }

    /// Stops serving the watcher, whose name is no longer ours, and shows the new owner's tray.
    async fn fall_back(&self, conn: &Connection) {
        self.unserve_watcher(conn).await;
        self.join_watcher(conn).await;
    }

    /// Stops serving the watcher; a failure is logged.
    async fn unserve_watcher(&self, conn: &Connection) {
        let removed = conn
            .object_server()
            .remove::<Watcher, _>(WATCHER_PATH)
            .await;
        if let Err(error) = removed {
            log_unserve_failed(&error);
        }
    }

    /// Shows the tray of the watcher another process owns, replacing any host mode running.
    pub(super) async fn join_watcher(&self, conn: &Connection) {
        log_host_only();
        let host = HostMode::start(conn.clone(), self.tray.clone());
        *self.host.lock().await = Some(host);
    }

    /// Serves the `StatusNotifierWatcher` interface; does nothing when it is served already. The
    /// guard matters: the `NameAcquired` that follows a grant requested by
    /// [`Self::claim_watcher`] reaches [`Self::take_over`] too, with the watcher served already.
    async fn serve_watcher(&self, conn: &Connection) -> Result<(), SniPortError> {
        let server = conn.object_server();
        if server.interface::<_, Watcher>(WATCHER_PATH).await.is_ok() {
            return Ok(());
        }
        let watcher = Watcher::new(
            self.tray.clone(),
            conn.clone(),
            tokio::runtime::Handle::current(),
        );
        let _rejected: Option<Watcher> = server
            .at::<&str, Watcher>(WATCHER_PATH, watcher)
            .await
            .map_err(|error| start_failed(&error))?;
        Ok(())
    }
}

/// Logs that this process owns the watcher name, out of line to keep its caller under `cognitive_complexity`.
fn log_watcher_claimed() {
    info!("Successfully claimed org.kde.StatusNotifierWatcher");
}

/// Logs that the bus refused the watcher name, so this process only hosts, out of line to keep its caller under `cognitive_complexity`.
fn log_request_failed(error: &zbus::Error) {
    warn!("The bus refused org.kde.StatusNotifierWatcher ({error}). Running as a host on it.");
}

/// Logs that another process owns the watcher, so this one only hosts until the name is handed over, out of line to keep its caller under `cognitive_complexity`.
fn log_host_only() {
    info!("org.kde.StatusNotifierWatcher is owned by another process. Running as a host on it.");
}

/// Logs that the watcher could not be served after the name was acquired, out of line to keep its caller under `cognitive_complexity`.
fn log_take_over_failed(error: &SniPortError) {
    error!("Failed to take over org.kde.StatusNotifierWatcher: {error}");
}

/// Logs that the watcher object could not be removed after the name was lost, out of line to keep its caller under `cognitive_complexity`.
fn log_unserve_failed(error: &zbus::Error) {
    error!("Failed to stop serving org.kde.StatusNotifierWatcher: {error}");
}

#[cfg(test)]
mod tests {
    use super::{NameEvent, SniAdapter, WATCHER_NAME, watcher_event};
    use crate::adapters::tests::fixtures::item;
    use crate::ports::SniPort;
    use cranky_config::domain::Config;
    use cranky_events::signals::SignalHub;
    use cranky_events::state::systray::{SystrayActionCall, SystrayActionName, SystrayId};
    use cranky_test_utils::capture_logs;
    use std::sync::Arc;

    #[test]
    fn test_trigger_action_logs_a_missing_connection_and_an_unknown_item() {
        let adapter = SniAdapter::new(Arc::new(SignalHub::new(Config::default())));
        let call = SystrayActionCall::new(SystrayActionName::Activate, None);
        let logs = capture_logs(|| {
            let id = SystrayId::new("ghost");
            let result = cranky_test_utils::block_on(adapter.trigger_action(&id, &call));
            assert!(result.is_ok());
        });
        let span = "trigger_action{id=SystrayId(\"ghost\") action=Activate pos=None}";
        let target = "cranky_systray::adapters::sni_adapter";
        assert_eq!(
            logs,
            format!(
                "ERROR {span}: {target}: trigger_action: No D-Bus connection available when \
                 trying to trigger action 'Activate' on ghost\n\
                 ERROR {span}: {target}: trigger_action: Systray item ID 'ghost' not found in \
                 registry when trying to trigger action 'Activate'\n"
            )
        );
    }

    #[test]
    fn test_trigger_action_on_a_tracked_item_without_a_connection_logs_only_the_connection() {
        let adapter = SniAdapter::new(Arc::new(SignalHub::new(Config::default())));
        let id = SystrayId::new("app");
        let tracked = item("app", ":1.42");
        cranky_test_utils::block_on(adapter.tray.insert_and_publish(id.clone(), tracked));
        let call = SystrayActionCall::new(SystrayActionName::Activate, None);
        let logs = capture_logs(|| {
            let result = cranky_test_utils::block_on(adapter.trigger_action(&id, &call));
            assert!(result.is_ok());
        });
        let span = "trigger_action{id=SystrayId(\"app\") action=Activate pos=None}";
        let target = "cranky_systray::adapters::sni_adapter";
        assert_eq!(
            logs,
            format!(
                "ERROR {span}: {target}: trigger_action: No D-Bus connection available when \
                 trying to trigger action 'Activate' on app\n"
            )
        );
    }

    #[test]
    fn test_the_watcher_name_passes_the_event_through() {
        assert_eq!(
            watcher_event(WATCHER_NAME, NameEvent::Lost),
            Some(NameEvent::Lost)
        );
        assert_eq!(
            watcher_event(WATCHER_NAME, NameEvent::Acquired),
            Some(NameEvent::Acquired)
        );
    }

    #[test]
    fn test_another_name_is_filtered_out_of_the_events() {
        assert_eq!(watcher_event(":1.7", NameEvent::Lost), None);
        assert_eq!(
            watcher_event("org.kde.StatusNotifierHost", NameEvent::Acquired),
            None
        );
        assert_eq!(watcher_event("", NameEvent::Lost), None);
    }
}
