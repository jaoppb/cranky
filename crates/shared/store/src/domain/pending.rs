//! When a changed owner is to be written.
use std::time::{Duration, Instant};

/// How long after the last change the file is written.
const QUIET: Duration = Duration::from_secs(1);

/// The longest a change waits, however often others follow it.
const LATEST: Duration = Duration::from_secs(5);

/// The changes of an owner that no file holds yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pending {
    first: Instant,
    last: Instant,
}

impl Pending {
    /// `earlier` with a change made at `now` added to it.
    pub(crate) fn changed(earlier: Option<Self>, now: Instant) -> Self {
        Self {
            first: earlier.map_or(now, |pending| pending.first),
            last: now,
        }
    }

    /// When the file is to be written.
    pub(crate) fn due(self) -> Instant {
        let quiet = self.last.checked_add(QUIET).unwrap_or(self.last);
        let latest = self.first.checked_add(LATEST).unwrap_or(self.first);
        quiet.min(latest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_write_waits_a_second_after_the_last_change() {
        let start = Instant::now();
        let later = start + Duration::from_millis(600);

        let pending = Pending::changed(Some(Pending::changed(None, start)), later);

        assert_eq!(pending.due(), later + QUIET);
    }

    #[test]
    fn test_changes_without_pause_are_written_five_seconds_after_the_first() {
        let start = Instant::now();

        let pending = (1..20).fold(Pending::changed(None, start), |pending, step| {
            Pending::changed(Some(pending), start + Duration::from_millis(500 * step))
        });

        assert_eq!(pending.due(), start + LATEST);
    }
}
