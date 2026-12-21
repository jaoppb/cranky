//! A point in time as the recorder needs it: the wall clock for the `start` of a line and the
//! monotonic clock for its length.
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Both clocks read at once. Tests build their own, so the core never reads a clock itself.
#[derive(Debug, Clone, Copy)]
pub(super) struct Moment {
    wall: i64,
    mono: Instant,
}

impl Moment {
    /// The moment `wall` Unix seconds and `mono` name.
    pub(super) const fn new(wall: i64, mono: Instant) -> Self {
        Self { wall, mono }
    }

    /// Now, by both clocks; a wall clock set before 1970 reads as the epoch.
    pub(super) fn now() -> Self {
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
            .unwrap_or_default();
        Self::new(wall, Instant::now())
    }

    /// Unix seconds by the wall clock.
    pub(super) const fn wall(self) -> i64 {
        self.wall
    }

    /// The reading of the monotonic clock.
    pub(super) const fn mono(self) -> Instant {
        self.mono
    }

    /// The whole seconds from `earlier` to this moment by the monotonic clock, rounded to the
    /// nearest second and never below 1.
    pub(super) fn seconds_since(self, earlier: Self) -> u64 {
        let elapsed = self.mono.saturating_duration_since(earlier.mono);
        let rounded = elapsed.saturating_add(Duration::from_millis(500));
        rounded.as_secs().max(1)
    }

    /// This moment `delay` later by the monotonic clock; the wall clock is left out, as nothing
    /// reads it from a moment in the future.
    pub(super) fn mono_after(self, delay: Duration) -> Instant {
        self.mono.checked_add(delay).unwrap_or(self.mono)
    }
}
