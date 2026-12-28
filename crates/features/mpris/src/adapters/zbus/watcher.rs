//! Watches the session bus for MPRIS players appearing and leaving, keeping the hub's MPRIS
//! state up to date.
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio_stream::StreamExt;

use cranky_dbus::domain::{BusType, NameChangedStream, NameOwnerChanged};
use cranky_dbus::ports::{DbusConnectionError, DbusConnectionPort};
use cranky_events::signals::SignalHub;
use cranky_primitives::ModuleId;

use super::player::add_player;
use super::position::{Schedule, follow_position_demand};
use super::publisher::{Publisher, Update};
use super::requests::MprisRequests;

/// How often the positions of the players are read while a module asks for them.
const POSITION_EVERY: Duration = Duration::from_secs(1);

/// Watches the session bus for MPRIS players and keeps the hub's MPRIS state current.
pub struct ZbusMprisAdapter {
    conn: Arc<dyn DbusConnectionPort>,
    publisher: Publisher,
    position_watchers: watch::Receiver<HashSet<ModuleId>>,
}

impl std::fmt::Debug for ZbusMprisAdapter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ZbusMprisAdapter")
            .field("publisher", &self.publisher)
            .finish_non_exhaustive()
    }
}

impl ZbusMprisAdapter {
    /// A watcher on `conn` that publishes to `hub`'s MPRIS channel.
    #[must_use]
    pub fn new(conn: Arc<dyn DbusConnectionPort>, hub: &SignalHub) -> Self {
        Self {
            conn,
            publisher: Publisher::new(hub.mpris_tx(), hub.config_rx()),
            position_watchers: hub.position_watchers_rx(),
        }
    }

    /// This watcher showing what `requests` published until the players report it.
    #[must_use]
    pub fn with_requests(mut self, requests: MprisRequests) -> Self {
        self.publisher = self.publisher.with_requests(requests);
        self
    }

    /// Starts watching for MPRIS players and their playback state changes.
    ///
    /// # Errors
    ///
    /// Returns [`DbusConnectionError`] if subscribing or querying D-Bus fails.
    pub async fn start_watching(&self) -> Result<(), DbusConnectionError> {
        log_watcher_starting();
        self.spawn_position_poll(POSITION_EVERY);
        tokio::spawn(self.publisher.clone().follow_config());
        self.load_initial_players().await?;
        self.watch_name_changes().await?;
        Ok(())
    }

    /// Starts sampling the positions every `every`, which it does only while a module asks.
    pub(super) fn spawn_position_poll(&self, every: Duration) {
        tokio::spawn(follow_position_demand(
            self.conn.clone(),
            self.publisher.requests().clone(),
            Schedule::new(self.position_watchers.clone(), every),
        ));
    }

    async fn load_initial_players(&self) -> Result<(), DbusConnectionError> {
        let names = self.conn.list_names(BusType::Session).await?;
        let players = names
            .into_iter()
            .filter(|name| name.as_str().starts_with("org.mpris.MediaPlayer2."));
        for name in players {
            add_player(&self.conn, &self.publisher, name).await;
        }
        Ok(())
    }

    async fn watch_name_changes(&self) -> Result<(), DbusConnectionError> {
        let stream = self.conn.subscribe_name_changes(BusType::Session).await?;
        let publisher = self.publisher.clone();
        let conn = self.conn.clone();

        tokio::spawn(follow_name_changes(stream, conn, publisher));

        Ok(())
    }
}

/// Logs that the watcher is starting.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_watcher_starting() {
    tracing::debug!("Starting MPRIS watcher...");
}

/// Applies each name change `stream` yields to the MPRIS state, until the stream ends.
async fn follow_name_changes(
    mut stream: NameChangedStream,
    conn: Arc<dyn DbusConnectionPort>,
    publisher: Publisher,
) {
    while let Some(event) = stream.next().await {
        apply_name_change(&conn, &publisher, event).await;
    }
}

/// Adds the MPRIS player whose name `event` shows appearing, or removes the one it shows
/// leaving; other names, and owner changes, are ignored.
async fn apply_name_change(
    conn: &Arc<dyn DbusConnectionPort>,
    publisher: &Publisher,
    event: NameOwnerChanged,
) {
    let name = event.name().as_str();
    if !name.starts_with("org.mpris.MediaPlayer2.") {
        return;
    }
    let player_name = name
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(name)
        .to_string();

    if event.is_new() {
        add_player(conn, publisher, event.name().clone()).await;
    } else if event.is_gone() {
        remove_player(publisher, &player_name);
    }
}

/// Removes `player_name` from the published state.
fn remove_player(publisher: &Publisher, player_name: &str) {
    log_player_gone(player_name);
    publisher.update(|state| {
        publisher.requests().forget(player_name);
        state.remove_player(player_name);
        Update::Changed
    });
}

/// Logs that the player `player_name` left the bus.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_player_gone(player_name: &str) {
    tracing::debug!("MPRIS player gone: {player_name}");
}
