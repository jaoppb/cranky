//! Samples the playback position of every player, which MPRIS never announces, and only while a
//! module asked for it.
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

use cranky_dbus::domain::{BusObject, BusType, Destination, Interface, Path, PropertyName};
use cranky_dbus::ports::DbusConnectionPort;
use cranky_events::state::mpris::{MprisNumber, MprisState};
use cranky_primitives::ModuleId;

use super::player::micros_of;
use super::requests::{MprisRequests, show};
use crate::domain::requested::Quantity;

/// When the positions are read: every `every`, while `watchers` is not empty.
#[derive(Debug)]
pub(super) struct Schedule {
    watchers: watch::Receiver<HashSet<ModuleId>>,
    every: Duration,
}

impl Schedule {
    /// A schedule following `watchers` that reads every `every`.
    pub(super) const fn new(watchers: watch::Receiver<HashSet<ModuleId>>, every: Duration) -> Self {
        Self { watchers, every }
    }

    /// Whether some module wants the positions now.
    fn wanted(&mut self) -> bool {
        !self.watchers.borrow_and_update().is_empty()
    }

    /// Waits for the demand to change; `false` once the hub is gone.
    async fn wait_for_demand(&mut self) -> bool {
        self.watchers.changed().await.is_ok()
    }

    /// Waits for the next round, or for the demand to change; `false` once the hub is gone.
    async fn wait_a_round(&mut self) -> bool {
        match tokio::time::timeout(self.every, self.watchers.changed()).await {
            Ok(changed) => changed.is_ok(),
            Err(_elapsed) => true,
        }
    }
}

/// Reads the position of every published player on each round of `schedule` while it is wanted,
/// and forgets every position when it stops being, until the hub is gone.
pub(super) async fn follow_position_demand(
    conn: Arc<dyn DbusConnectionPort>,
    requests: MprisRequests,
    mut schedule: Schedule,
) {
    loop {
        let alive = if schedule.wanted() {
            poll_positions(&conn, &requests).await;
            schedule.wait_a_round().await
        } else {
            clear_positions(&requests);
            schedule.wait_for_demand().await
        };
        if !alive {
            return;
        }
    }
}

/// Publishes the position of each player that has one now and that changed.
async fn poll_positions(conn: &Arc<dyn DbusConnectionPort>, requests: &MprisRequests) {
    let names: Vec<String> = requests.tx().borrow().players().keys().cloned().collect();
    for name in names {
        // A failed read is skipped: the player is probably leaving, and the watcher removes it.
        let Some(position) = read_position(conn, &name).await else {
            continue;
        };
        requests
            .tx()
            .send_if_modified(|state| store_position(state, requests, (&name, position)));
    }
}

async fn read_position(conn: &Arc<dyn DbusConnectionPort>, player: &str) -> Option<MprisNumber> {
    let object = BusObject::new(
        BusType::Session,
        Destination::new(format!("org.mpris.MediaPlayer2.{player}")),
        Path::new("/org/mpris/MediaPlayer2"),
    );
    let interface = Interface::new("org.mpris.MediaPlayer2.Player");
    let props = conn.get_all_properties(&object, &interface).await.ok()?;
    micros_of(props.get(&PropertyName::new("Position")))
}

/// Forgets every position, publishing only if one was known.
fn clear_positions(requests: &MprisRequests) {
    requests.tx().send_if_modified(|state| {
        let names: Vec<String> = state.players().keys().cloned().collect();
        // Every player is cleared, so this does not stop at the first one.
        let cleared = names.iter().filter(|name| {
            requests.drop_position(name);
            show(state, name, (Quantity::Position, None))
        });
        cleared.count() > 0
    });
}

/// Sets the position of a player to the one it reports, or the one still asked of it; `true` when
/// that changed it.
fn store_position(
    state: &mut MprisState,
    requests: &MprisRequests,
    report: (&str, MprisNumber),
) -> bool {
    let (name, position) = report;
    let Some(player) = state.players().get(name) else {
        return false;
    };
    let shown = requests.reported(player, (Quantity::Position, position));
    show(state, name, (Quantity::Position, Some(shown.value())))
}
