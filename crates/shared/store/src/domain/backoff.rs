//! The wait after a failed write, shared by every owner. The rule is the stats recorder's.
use std::time::{Duration, Instant};

/// The wait after the first failure.
const FIRST_WAIT: Duration = Duration::from_secs(1);

/// The longest wait between two tries.
const MAX_WAIT: Duration = Duration::from_secs(3600);

/// Whether the disk is trusted: working, or failed and left alone until `until`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Backoff {
    #[default]
    Working,
    Waiting {
        until: Instant,
        wait: Duration,
    },
}

impl Backoff {
    /// Records a failure at `now`; a failure while a wait is still running changes nothing.
    /// Returns whether it is the first one, the one to warn about.
    pub(crate) fn fail(&mut self, now: Instant) -> bool {
        let wait = match *self {
            Self::Working => FIRST_WAIT,
            Self::Waiting { until, .. } if now < until => return false,
            Self::Waiting { wait, .. } => wait.saturating_mul(2).min(MAX_WAIT),
        };
        let first = *self == Self::Working;
        let until = now.checked_add(wait).unwrap_or(now);
        *self = Self::Waiting { until, wait };
        first
    }

    /// Records that the disk was written. Returns whether it had failed before.
    pub(crate) fn succeed(&mut self) -> bool {
        std::mem::take(self) != Self::Working
    }

    /// Until when nothing is to be written, `None` when the disk works.
    pub(crate) const fn until(self) -> Option<Instant> {
        match self {
            Self::Working => None,
            Self::Waiting { until, .. } => Some(until),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_wait_doubles_from_a_second_up_to_an_hour_and_warns_once() {
        let mut backoff = Backoff::default();
        let mut now = Instant::now();
        let mut waits = Vec::new();
        let mut warnings = 0;
        for _ in 0..14 {
            warnings += usize::from(backoff.fail(now));
            let until = backoff.until().unwrap();
            waits.push((until - now).as_secs());
            now = until;
        }

        assert_eq!(warnings, 1);
        assert_eq!(waits[..4], [1, 2, 4, 8]);
        assert_eq!(waits[11..], [2048, 3600, 3600]);
    }

    #[test]
    fn test_a_failure_during_the_wait_does_not_lengthen_it() {
        let mut backoff = Backoff::default();
        let now = Instant::now();
        backoff.fail(now);

        backoff.fail(now);

        assert_eq!(backoff.until(), Some(now + FIRST_WAIT));
    }

    #[test]
    fn test_a_write_after_a_failure_is_reported_once_and_starts_over() {
        let mut backoff = Backoff::default();
        let now = Instant::now();
        backoff.fail(now);

        assert!(backoff.succeed());
        assert!(!backoff.succeed());
        assert!(backoff.fail(now));
    }
}
