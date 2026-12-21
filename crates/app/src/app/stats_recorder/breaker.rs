//! The circuit breaker of the recorder: after a failed write nothing is read or written for a
//! growing wait, then recording is tried again, and the first line written closes it.
use std::time::{Duration, Instant};

/// The longest wait between two tries.
const MAX_WAIT: Duration = Duration::from_secs(3600);

/// Where the recorder is after its last write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Breaker {
    /// Recording normally.
    Closed,
    /// A write failed: nothing is read or written until `until`; `wait` is how long this pause
    /// lasts.
    Open { until: Instant, wait: Duration },
    /// The pause ended and recording is on trial; `wait` is the pause that just ended.
    HalfOpen { wait: Duration },
}

impl Breaker {
    /// Records that a write failed at `now`. The pause is `first` after a failure while closed
    /// and twice the last one, up to an hour, after a failure on trial. Returns the pause when it
    /// is the failure to be warned about, which is the one that opens a closed breaker.
    pub(super) fn fail(&mut self, now: Instant, first: Duration) -> Option<Duration> {
        let (wait, warn) = match *self {
            Self::Closed => (first, true),
            Self::HalfOpen { wait } => (wait.saturating_mul(2).min(MAX_WAIT), false),
            Self::Open { .. } => return None,
        };
        let until = now.checked_add(wait).unwrap_or(now);
        *self = Self::Open { until, wait };
        warn.then_some(wait)
    }

    /// Ends the pause when `now` is past it, which puts the breaker on trial. Returns whether it
    /// did.
    pub(super) fn resume(&mut self, now: Instant) -> bool {
        match *self {
            Self::Open { until, wait } if now >= until => {
                *self = Self::HalfOpen { wait };
                true
            }
            Self::Open { .. } | Self::Closed | Self::HalfOpen { .. } => false,
        }
    }

    /// Records that a line was written. Returns whether the breaker was on trial and closed.
    pub(super) const fn succeed(&mut self) -> bool {
        let recovered = matches!(self, Self::HalfOpen { .. });
        if recovered {
            *self = Self::Closed;
        }
        recovered
    }

    /// When the pause ends, `None` unless the breaker is open.
    pub(super) const fn retry_at(&self) -> Option<Instant> {
        match self {
            Self::Open { until, .. } => Some(*until),
            Self::Closed | Self::HalfOpen { .. } => None,
        }
    }

    /// Whether a failure to write now would be the first of its kind and worth a warning.
    pub(super) const fn is_closed(&self) -> bool {
        matches!(self, Self::Closed)
    }

    /// Whether nothing is read or written.
    pub(super) const fn is_open(&self) -> bool {
        matches!(self, Self::Open { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn the_first_failure_opens_it_for_the_interval_and_asks_for_a_warning() {
        let now = Instant::now();
        let mut breaker = Breaker::Closed;
        assert_eq!(breaker.fail(now, MINUTE), Some(MINUTE));
        assert_eq!(breaker.retry_at(), Some(now + MINUTE));
    }

    #[test]
    fn it_resumes_only_when_the_pause_is_over() {
        let now = Instant::now();
        let mut breaker = Breaker::Closed;
        breaker.fail(now, MINUTE);
        assert!(!breaker.resume((now + MINUTE).checked_sub(Duration::from_secs(1)).unwrap()));
        assert!(breaker.is_open());
        assert!(breaker.resume(now + MINUTE));
        assert_eq!(breaker, Breaker::HalfOpen { wait: MINUTE });
    }

    #[test]
    fn a_failure_on_trial_doubles_the_wait_up_to_an_hour_without_a_warning() {
        let now = Instant::now();
        let mut breaker = Breaker::Closed;
        breaker.fail(now, MINUTE);
        let mut waits = Vec::new();
        for _ in 0..8 {
            assert!(breaker.resume(breaker.retry_at().unwrap()));
            assert_eq!(breaker.fail(now, MINUTE), None);
            waits.push(breaker.retry_at().unwrap() - now);
        }
        let seconds: Vec<u64> = waits.iter().map(Duration::as_secs).collect();
        assert_eq!(seconds, [120, 240, 480, 960, 1920, 3600, 3600, 3600]);
    }

    #[test]
    fn a_write_on_trial_closes_it_and_the_next_wait_starts_over() {
        let now = Instant::now();
        let mut breaker = Breaker::Closed;
        breaker.fail(now, MINUTE);
        breaker.resume(now + MINUTE);
        breaker.fail(now, MINUTE);
        breaker.resume(breaker.retry_at().unwrap());
        assert!(breaker.succeed());
        assert!(breaker.is_closed());
        assert!(!breaker.succeed(), "only a trial recovers");
        assert_eq!(breaker.fail(now, MINUTE), Some(MINUTE));
    }
}
