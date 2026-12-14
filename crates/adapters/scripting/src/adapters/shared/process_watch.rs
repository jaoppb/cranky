//! What both engines share of `sys.metrics.watch_processes`: the request it leaves for the module
//! to hand to the hub.
use cranky_events::signals::ProcessWatch;
use std::sync::{Arc, Mutex};

/// The latest `sys.metrics.watch_processes` call of a script that its module has not taken yet.
#[derive(Debug, Clone, Default)]
pub(in crate::adapters) struct ProcessWatchOutbox {
    latest: Arc<Mutex<Option<ProcessWatch>>>,
}

impl ProcessWatchOutbox {
    /// Records that the script watches the top processes, or stops; a later call replaces an
    /// earlier one that was not taken.
    pub(in crate::adapters) fn set(&self, request: ProcessWatch) {
        *self.locked() = Some(request);
    }

    /// Hands over the latest call, leaving none.
    pub(in crate::adapters) fn take(&self) -> Option<ProcessWatch> {
        self.locked().take()
    }

    /// The slot, even when a holder panicked.
    fn locked(&self) -> std::sync::MutexGuard<'_, Option<ProcessWatch>> {
        self.latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_latest_call_wins_and_is_taken_once() {
        let outbox = ProcessWatchOutbox::default();
        assert_eq!(outbox.take(), None);
        outbox.set(ProcessWatch::Start);
        outbox.set(ProcessWatch::Stop);
        assert_eq!(outbox.take(), Some(ProcessWatch::Stop));
        assert_eq!(outbox.take(), None);
    }
}
