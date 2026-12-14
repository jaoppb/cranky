//! What both engines share of `sys.brightness`: the queue its `set` and `step` fill, and the
//! reading of the numbers a script wrote.
use cranky_events::state::brightness::{BrightnessChange, BrightnessRequest};
use cranky_primitives::numeric::f64_to_i64;
use std::sync::{Arc, Mutex};

/// The brightness requests a script queued with `sys.brightness` and its module has not taken
/// yet.
#[derive(Debug, Clone, Default)]
pub(in crate::adapters) struct BrightnessOutbox {
    queued: Arc<Mutex<Vec<BrightnessRequest>>>,
}

impl BrightnessOutbox {
    /// Queues a request to set the brightness of `monitor` to `percent`, rounded to a whole
    /// percentage.
    pub(in crate::adapters) fn set(&self, monitor: String, percent: f64) {
        self.push(monitor, BrightnessChange::Set(f64_to_i64(percent.round())));
    }

    /// Queues a request to move the brightness of `monitor` by `delta` percentage points,
    /// rounded to a whole number.
    pub(in crate::adapters) fn step(&self, monitor: String, delta: f64) {
        self.push(monitor, BrightnessChange::Step(f64_to_i64(delta.round())));
    }

    fn push(&self, monitor: String, change: BrightnessChange) {
        self.locked().push(BrightnessRequest::new(monitor, change));
    }

    /// Hands over what is queued, leaving nothing.
    pub(in crate::adapters) fn take(&self) -> Vec<BrightnessRequest> {
        std::mem::take(&mut *self.locked())
    }

    /// The queue, even when a holder panicked.
    fn locked(&self) -> std::sync::MutexGuard<'_, Vec<BrightnessRequest>> {
        self.queued
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_set_and_step_queue_rounded_requests_in_order_and_empty_when_taken() {
        let outbox = BrightnessOutbox::default();
        outbox.set("eDP-1".into(), 41.6);
        outbox.step("eDP-1".into(), -4.4);
        let taken = outbox.take();
        let changes: Vec<_> = taken.iter().map(BrightnessRequest::change).collect();
        assert_eq!(
            changes,
            [BrightnessChange::Set(42), BrightnessChange::Step(-4)]
        );
        assert_eq!(taken.first().map(BrightnessRequest::monitor), Some("eDP-1"));
        assert_eq!(outbox.take(), Vec::new());
    }

    #[test]
    fn test_a_number_that_is_not_one_asks_for_zero() {
        let outbox = BrightnessOutbox::default();
        outbox.set("eDP-1".into(), f64::NAN);
        let changes: Vec<_> = outbox
            .take()
            .iter()
            .map(BrightnessRequest::change)
            .collect();
        assert_eq!(changes, [BrightnessChange::Set(0)]);
    }
}
