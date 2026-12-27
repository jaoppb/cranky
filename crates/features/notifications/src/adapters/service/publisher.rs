//! Publishing to the hub, at most once per window.
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use cranky_events::state::notifications::NotificationsState;

/// The least time between two publishings of changes. Longer in tests, so that they can tell
/// what happens inside it.
pub(super) const WINDOW: Duration = if cfg!(test) {
    Duration::from_millis(200)
} else {
    Duration::from_millis(50)
};

/// The hub's notification state, and when it was last changed.
#[derive(Debug)]
pub(super) struct Publisher {
    state_tx: watch::Sender<NotificationsState>,
    last: Option<Instant>,
    due: Option<Instant>,
}

impl Publisher {
    pub(super) const fn new(state_tx: watch::Sender<NotificationsState>) -> Self {
        Self {
            state_tx,
            last: None,
            due: None,
        }
    }

    /// When a change that was held back is to be offered again.
    pub(super) const fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Publishes what `state` gives, or, inside the window of the last change, holds it back
    /// until the window ends.
    pub(super) fn offer(&mut self, state: impl FnOnce() -> NotificationsState) {
        let window_end = self.last.and_then(|last| last.checked_add(WINDOW));
        match window_end.filter(|end| *end > Instant::now()) {
            Some(end) => self.due = Some(end),
            None => self.publish(state()),
        }
    }

    /// Publishes `state` now, waking the modules only when it differs from the published one.
    pub(super) fn publish(&mut self, state: NotificationsState) {
        self.due = None;
        let modified = self.state_tx.send_if_modified(|current| {
            let changed = *current != state;
            *current = state;
            changed
        });
        if modified {
            self.last = Some(Instant::now());
        }
    }
}
