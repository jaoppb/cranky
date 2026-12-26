//! One moment, as both clocks of the machine tell it.
use std::time::Instant;

/// A moment on the wall clock, which entries are dated by, and on the monotonic one, which
/// deadlines are counted on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    unix_seconds: i64,
    instant: Instant,
}

impl Moment {
    /// The moment `instant`, at `unix_seconds` seconds since the Unix epoch.
    #[must_use]
    pub const fn new(unix_seconds: i64, instant: Instant) -> Self {
        Self {
            unix_seconds,
            instant,
        }
    }

    /// The seconds since the Unix epoch.
    pub(super) const fn unix_seconds(self) -> i64 {
        self.unix_seconds
    }

    /// The reading of the monotonic clock.
    pub(super) const fn instant(self) -> Instant {
        self.instant
    }
}
