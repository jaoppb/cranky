//! The session bus of a notification daemon, over zbus: a connection of its own that serves
//! `org.freedesktop.Notifications` and waits its turn for the name.
mod hints;
mod interface;
mod name;

use std::time::Duration;

use async_trait::async_trait;
use cranky_events::state::notifications::Invocation;
use cranky_images::domain::shelf::PictureShelf;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use zbus::Connection;
use zbus::connection::Builder;
use zbus::fdo::DBusProxy;
use zbus::names::WellKnownName;

use crate::adapters::pictures::PictureLoader;
use crate::domain::close::Close;
use crate::ports::{BusError, BusEvent, NotificationBus, NotificationSession};
use interface::Notifications;

/// The name of the notification daemon of a session.
const NAME: &str = "org.freedesktop.Notifications";

/// The path its object is served at.
const PATH: &str = "/org/freedesktop/Notifications";

/// How long saying something to the bus may take, so a bus that stops answering never stalls
/// the service.
const SAYING: Duration = Duration::from_secs(1);

/// How many events may wait for the service before callers are held back.
const BACKLOG: usize = 64;

/// The session bus named by `DBUS_SESSION_BUS_ADDRESS`, read at each connection.
#[derive(Debug, Clone)]
pub struct ZbusNotificationBus {
    pictures: PictureLoader,
}

impl ZbusNotificationBus {
    /// The bus whose notifications keep their pictures in `shelf`.
    #[must_use]
    pub fn new(shelf: PictureShelf) -> Self {
        Self {
            pictures: PictureLoader::new(shelf),
        }
    }
}

#[async_trait]
impl NotificationBus for ZbusNotificationBus {
    async fn connect(&self) -> Result<Box<dyn NotificationSession>, BusError> {
        let (events_tx, events) = mpsc::channel(BACKLOG);
        let connection = serve(events_tx.clone(), self.pictures.clone())
            .await
            .map_err(|error| failed(&error))?;
        let follower = name::claim(&connection, events_tx)
            .await
            .map_err(|error| failed(&error))?;
        Ok(Box::new(Session {
            connection,
            events,
            follower,
        }))
    }
}

/// A connection to the session bus that serves the notification object.
async fn serve(
    events: mpsc::Sender<BusEvent>,
    pictures: PictureLoader,
) -> zbus::Result<Connection> {
    Builder::session()
        .serve_at(PATH, Notifications::new(events, pictures))
        .build()
        .await
}

fn failed(error: &zbus::Error) -> BusError {
    BusError::Connection(error.to_string())
}

/// One connection, and the task that follows who has the name on it.
#[derive(Debug)]
struct Session {
    connection: Connection,
    events: mpsc::Receiver<BusEvent>,
    follower: JoinHandle<()>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.follower.abort();
    }
}

impl Session {
    async fn emit_closed(&self, close: Close) -> zbus::Result<()> {
        let body = (close.id(), close.reason().number());
        self.emit("NotificationClosed", &body).await
    }

    /// The token goes first, so the app has it when it hears of the action.
    async fn emit_invoked(&self, invocation: &Invocation) -> zbus::Result<()> {
        let id = invocation.id();
        if let Some(token) = invocation.token() {
            self.emit("ActivationToken", &(id, token.as_str())).await?;
        }
        self.emit("ActionInvoked", &(id, invocation.key())).await
    }

    async fn emit<B>(&self, signal: &str, body: &B) -> zbus::Result<()>
    where
        B: serde::Serialize + zbus::DynamicType + Sync,
    {
        self.connection
            .emit_signal(None::<&str>, PATH, NAME, signal, body)
            .await
    }

    async fn give_up_the_name(&self) -> zbus::Result<()> {
        let bus = DBusProxy::new(&self.connection).await?;
        bus.release_name(WellKnownName::from_static_str(NAME)?)
            .await?;
        Ok(())
    }
}

/// `said`, within [`SAYING`].
async fn in_time(said: impl Future<Output = zbus::Result<()>>) -> Result<(), BusError> {
    let outcome = tokio::time::timeout(SAYING, said).await;
    let outcome = outcome.map_err(|elapsed| BusError::Connection(elapsed.to_string()))?;
    outcome.map_err(|error| failed(&error))
}

#[async_trait]
impl NotificationSession for Session {
    async fn next(&mut self) -> Result<BusEvent, BusError> {
        tokio::select! {
            Some(event) = self.events.recv() => Ok(event),
            () = self.connection.closed() => Err(BusError::Connection("it was closed".into())),
        }
    }

    async fn closed(&mut self, close: Close) -> Result<(), BusError> {
        in_time(self.emit_closed(close)).await
    }

    async fn invoked(&mut self, invocation: &Invocation) -> Result<(), BusError> {
        in_time(self.emit_invoked(invocation)).await
    }

    async fn release(&mut self) -> Result<(), BusError> {
        // Aborted first: it asks for the name again when nobody has it.
        self.follower.abort();
        in_time(self.give_up_the_name()).await
    }
}
