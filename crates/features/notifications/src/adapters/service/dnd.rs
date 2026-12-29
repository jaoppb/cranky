//! Do not disturb as it is kept across restarts.
use std::sync::Arc;

use tokio::sync::watch;

use cranky_events::state::notifications::{DoNotDisturb, NotificationRequest};
use cranky_store::domain::{OwnerName, StoreError, Value};
use cranky_store::ports::{OwnerStore, Store};

use super::Running;

/// The key of the saved boolean.
const KEY: &str = "dnd";

/// The saved do not disturb, and what the service last knew of it.
pub(super) struct SavedDnd {
    owner: Arc<dyn OwnerStore>,
    clears: watch::Receiver<u64>,
    known: DoNotDisturb,
}

impl SavedDnd {
    pub(super) fn open(store: &dyn Store) -> Self {
        let owner = store.open(&OwnerName::notifications());
        // Before the first read, so no clear falls between the two.
        let clears = owner.cleared();
        Self {
            owner,
            clears,
            known: DoNotDisturb::Inactive,
        }
    }

    /// What is saved now: off when nothing is, or when it is not a boolean.
    pub(super) fn read(&mut self) -> DoNotDisturb {
        let active = self.owner.get(KEY) == Some(Value::Bool(true));
        self.known = DoNotDisturb::from(active);
        self.known
    }

    /// Saves `dnd` when it is not what was last known, so an owner that was cleared stays empty
    /// until do not disturb next changes.
    pub(super) fn save(&mut self, dnd: DoNotDisturb) {
        if dnd == self.known {
            return;
        }
        self.known = dnd;
        let value = Value::Bool(dnd == DoNotDisturb::Active);
        if let Err(error) = self.owner.set(KEY, value) {
            log_not_saved(&error);
        }
    }

    /// Resolves once the owner is cleared; never when the store is gone.
    pub(super) async fn cleared(&mut self) {
        if self.clears.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }

    /// Whether a clear happened that [`Self::cleared`] has not told of yet; it counts as told.
    pub(super) fn clear_is_waiting(&mut self) -> bool {
        let waiting = self.clears.has_changed().unwrap_or(false);
        if waiting {
            self.clears.mark_unchanged();
        }
        waiting
    }
}

impl Running {
    /// Reads again after a clear that was not taken up yet, before anything is done on top of
    /// what it removed.
    pub(super) fn take_up_a_clear(&mut self) {
        if self.saved.clear_is_waiting() {
            self.read_again();
        }
    }

    /// Takes do not disturb from what is saved now, writing nothing.
    pub(super) fn read_again(&mut self) {
        let dnd = self.saved.read();
        let closes = self.store.apply(NotificationRequest::SetDnd(dnd));
        self.queue(closes);
    }
}

/// Logs that do not disturb holds for this run only.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_not_saved(error: &StoreError) {
    tracing::warn!("Do not disturb is not remembered: {error}");
}
