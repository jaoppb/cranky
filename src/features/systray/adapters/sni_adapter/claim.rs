//! Owning `org.kde.StatusNotifierWatcher` without taking it from anyone: the tray queues for the
//! name, serves the watcher for the request and keeps it only if the name is granted, and shows
//! the owner's tray (host mode) until then.
use super::SniAdapter;
use super::bus::start_failed;
use crate::features::systray::adapters::host::HostMode;
use crate::features::systray::adapters::watcher::Watcher;
use crate::features::systray::ports::SniPortError;
use tokio_stream::{Stream, StreamExt};
use tracing::{error, info};
use zbus::Connection;
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};

const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

/// A change in who owns the watcher name, as the bus tells this connection.
enum NameEvent {
    Acquired,
    Lost,
}

/// The bus's `NameAcquired` and `NameLost` signals for the watcher name, subscribed to now.
async fn name_events(
    bus: &DBusProxy<'_>,
) -> zbus::Result<impl Stream<Item = NameEvent> + Unpin + Send + use<>> {
    let acquired = bus.receive_name_acquired().await?.filter_map(|signal| {
        let args = signal.args().ok()?;
        (args.name().as_str() == WATCHER_NAME).then_some(NameEvent::Acquired)
    });
    let lost = bus.receive_name_lost().await?.filter_map(|signal| {
        let args = signal.args().ok()?;
        (args.name().as_str() == WATCHER_NAME).then_some(NameEvent::Lost)
    });
    Ok(acquired.merge(lost))
}

impl SniAdapter {
    /// Requests the watcher name in the bus's queue: no replacing the owner, no allowing to be
    /// replaced, no giving up when it is taken. The watcher is served before the request, so a
    /// client that sees the name appear can register at once; it is removed again when the name
    /// is taken, and the owner's tray is shown until the name is handed over.
    pub(super) async fn claim_watcher(&self, conn: &Connection) -> Result<(), SniPortError> {
        let bus = DBusProxy::new(conn)
            .await
            .map_err(|error| start_failed(&error))?;
        // Subscribed before the request, so the signal that follows it is not missed.
        let events = name_events(&bus)
            .await
            .map_err(|error| start_failed(&error))?;
        self.serve_watcher(conn).await?;
        let reply = self.request_watcher_name(conn).await?;
        match reply {
            RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner => {}
            // `Exists` only answers a request with `DO_NOT_QUEUE`, which this one never sets; it
            // is treated as queued to be safe.
            RequestNameReply::InQueue | RequestNameReply::Exists => {
                self.unserve_watcher(conn).await;
                self.join_watcher(conn).await;
            }
        }
        tokio::spawn(self.clone().follow_name(conn.clone(), events));
        Ok(())
    }

    /// Requests the watcher name, removing the watcher served for it when the request fails.
    async fn request_watcher_name(
        &self,
        conn: &Connection,
    ) -> Result<RequestNameReply, SniPortError> {
        let reply = conn
            .request_name_with_flags(WATCHER_NAME, RequestNameFlags::empty())
            .await;
        if reply.is_err() {
            self.unserve_watcher(conn).await;
        }
        reply.map_err(|error| start_failed(&error))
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
    async fn join_watcher(&self, conn: &Connection) {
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
