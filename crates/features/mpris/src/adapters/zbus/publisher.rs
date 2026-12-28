//! The one way the players of the hub's MPRIS state change, choosing the active player with
//! every change.
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::watch;

use cranky_config::domain::Config;
use cranky_events::state::mpris::MprisState;

use super::requests::MprisRequests;
use crate::domain::selection::Selection;

/// Publishes changes of the players; its clones share what the choice remembers.
#[derive(Debug, Clone)]
pub(super) struct Publisher {
    tx: watch::Sender<MprisState>,
    requests: MprisRequests,
    config: watch::Receiver<Config>,
    selection: Arc<Mutex<Selection>>,
}

impl Publisher {
    /// A publisher to `tx` that chooses as the `[mpris]` table of `config` says.
    pub(super) fn new(tx: watch::Sender<MprisState>, config: watch::Receiver<Config>) -> Self {
        Self {
            requests: MprisRequests::new(tx.clone()),
            tx,
            config,
            selection: Arc::default(),
        }
    }

    /// The requests the reports of the players are checked against.
    pub(super) const fn requests(&self) -> &MprisRequests {
        &self.requests
    }

    /// This publisher checking reports against `requests` instead of its own.
    pub(super) fn with_requests(mut self, requests: MprisRequests) -> Self {
        self.requests = requests;
        self
    }

    /// Applies `change` to the state, chooses the active player and publishes both at once,
    /// unless `change` answers that it left the players alone.
    pub(super) fn update(&self, change: impl FnOnce(&mut MprisState) -> Update) {
        self.tx
            .send_if_modified(|state| self.apply(state, change) == Update::Changed);
    }

    /// Applies `change` to `state` and, when it touched the players, chooses the active one.
    fn apply(
        &self,
        state: &mut MprisState,
        change: impl FnOnce(&mut MprisState) -> Update,
    ) -> Update {
        let update = change(state);
        if update == Update::Changed {
            self.choose(state);
        }
        update
    }

    /// Chooses the active player again after every change of the configuration, publishing
    /// when it is another one, until the hub is gone.
    pub(super) async fn follow_config(self) {
        let mut config = self.config.clone();
        while config.changed().await.is_ok() {
            self.tx
                .send_if_modified(|state| self.moves_the_active_player(state));
        }
    }

    /// Chooses the active player of `state` again; whether it is another one.
    fn moves_the_active_player(&self, state: &mut MprisState) -> bool {
        let before = state.active_player().cloned();
        self.choose(state);
        state.active_player() != before.as_ref()
    }

    fn choose(&self, state: &mut MprisState) {
        let mut selection = self
            .selection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        selection.choose(state, self.config.borrow().mpris());
    }
}

/// Whether a change touched the players.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Update {
    /// It did.
    Changed,
    /// There was nothing to change.
    Unchanged,
}
