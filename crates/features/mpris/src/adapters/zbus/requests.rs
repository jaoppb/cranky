//! Publishes what a control asks of a player at once, and holds it over the reports the player
//! makes before it has done it.
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::watch;
use tokio::time::Instant;

use cranky_events::state::mpris::{
    MprisCommand, MprisControl, MprisNumber, MprisState, PlaybackStatus, PlayerState,
};

use super::control_plan::plan;
use crate::domain::requested::{HOLD, Motion, Quantity, Requested, Sample};

/// The requests no player has confirmed yet; its clones share them.
#[derive(Debug, Clone)]
pub struct MprisRequests {
    tx: watch::Sender<MprisState>,
    pending: Arc<Mutex<Requested>>,
}

/// One published request, to take back when its call fails.
#[derive(Debug, Clone)]
pub struct Request {
    requests: MprisRequests,
    key: (String, Quantity),
    serial: u64,
}

impl Request {
    /// Shows what the player last reported again, unless a later request replaced this one.
    pub fn revert(&self) {
        self.requests.tx.send_if_modified(|state| {
            let last = self.requests.pending().give_up(&self.key, self.serial);
            let (name, quantity) = &self.key;
            last.is_some_and(|value| show(state, name, (*quantity, Some(value))))
        });
    }
}

impl MprisRequests {
    /// Requests published to `tx`, none pending yet.
    #[must_use]
    pub fn new(tx: watch::Sender<MprisState>) -> Self {
        Self {
            tx,
            pending: Arc::default(),
        }
    }

    /// Publishes the position or volume `control` asks for, for two seconds or until its player
    /// reports it; `None` when it asks for neither or the player cannot be asked.
    ///
    /// Must be called within a tokio runtime, which ends the wait.
    #[must_use]
    pub fn publish(&self, control: &MprisControl) -> Option<Request> {
        let mut asked = None;
        self.tx.send_if_modified(|state| {
            asked = self.record(state, control);
            asked.is_some()
        });
        let request = asked?;
        let expiring = request.clone();
        tokio::spawn(async move {
            tokio::time::sleep(HOLD).await;
            expiring.revert();
        });
        Some(request)
    }

    fn record(&self, state: &mut MprisState, control: &MprisControl) -> Option<Request> {
        let name = control.player().as_str();
        let player = state.players().get(name)?;
        plan(control, Some(player)).ok()?;
        let (quantity, shown, target) = asked_of(control.command(), player)?;
        let key = (name.to_string(), quantity);
        let shown = Sample::new(shown, Instant::now());
        let serial = self.pending().request(key.clone(), (shown, target));
        show(state, name, (quantity, Some(target)));
        Some(Request {
            requests: self.clone(),
            key,
            serial,
        })
    }

    pub(super) const fn tx(&self) -> &watch::Sender<MprisState> {
        &self.tx
    }

    /// What to show now that the player `name` reports `value`.
    pub(super) fn reported(
        &self,
        player: &PlayerState,
        report: (Quantity, MprisNumber),
    ) -> MprisNumber {
        let (quantity, value) = report;
        let motion = motion_of(player, quantity);
        let key = (player_key(player), quantity);
        let report = Sample::new(value.value(), Instant::now());
        MprisNumber::new(self.pending().report(&key, (report, motion)))
    }

    /// Ends the wait for a position of `name`, whose player moved by itself; what it last
    /// reported.
    pub(super) fn drop_position(&self, name: &str) -> Option<MprisNumber> {
        let key = (name.to_string(), Quantity::Position);
        self.pending().drop_request(&key).map(MprisNumber::new)
    }

    /// Ends every wait for the player `name`, which left.
    pub(super) fn forget(&self, name: &str) {
        let mut pending = self.pending();
        for quantity in [Quantity::Position, Quantity::Volume] {
            pending.drop_request(&(name.to_string(), quantity));
        }
    }

    fn pending(&self) -> MutexGuard<'_, Requested> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The name `player` is published under.
fn player_key(player: &PlayerState) -> String {
    player.name().as_str().to_string()
}

fn motion_of(player: &PlayerState, quantity: Quantity) -> Motion {
    let playing = player.status() == &PlaybackStatus::Playing;
    if quantity == Quantity::Position && playing {
        return Motion::Advancing;
    }
    Motion::Still
}

/// What `command` changes of `player`: the value it shows now and the one asked for.
fn asked_of(command: MprisCommand, player: &PlayerState) -> Option<(Quantity, f64, f64)> {
    let position = player.position().map(MprisNumber::value);
    let volume = player.volume().map(MprisNumber::value);
    let length = player.length().map_or(f64::MAX, MprisNumber::value);
    match command {
        MprisCommand::SetPosition(target) => Some((Quantity::Position, position?, target.value())),
        MprisCommand::Seek(offset) => {
            let target = (position? + offset.value()).min(length).max(0.0);
            Some((Quantity::Position, position?, target))
        }
        MprisCommand::SetVolume(target) => Some((Quantity::Volume, volume?, target.value())),
        MprisCommand::StepVolume(delta) => {
            let target = (volume? + delta.value()).clamp(0.0, 1.0);
            Some((Quantity::Volume, volume?, target))
        }
        _ => None,
    }
}

/// Sets the position or volume of the player `name`; `true` when that changed it.
pub(super) fn show(state: &mut MprisState, name: &str, value: (Quantity, Option<f64>)) -> bool {
    let Some(mut player) = state.players().get(name).cloned() else {
        return false;
    };
    let before = player.clone();
    let (quantity, number) = (value.0, value.1.map(MprisNumber::new));
    match quantity {
        Quantity::Position => player.set_position(number),
        Quantity::Volume => player.set_volume(number),
    }
    if player == before {
        return false;
    }
    state.insert_player(name.to_string(), player);
    true
}
