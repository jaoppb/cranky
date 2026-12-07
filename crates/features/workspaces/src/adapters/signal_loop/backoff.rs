//! Spaces out the resyncs that follow a failed state query, so a window manager that keeps
//! failing is asked, and logged about, a bounded number of times rather than once per batch.

/// The most inconsistent batches a failing window manager is left alone for.
const MAX_SKIP: u32 = 64;

/// How many inconsistent batches to skip before the next resync, doubling after each failure
/// up to [`MAX_SKIP`], and the last error logged, so the same one is not logged again.
///
/// Counted in batches rather than time, so it needs no clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ResyncBackoff {
    skip_remaining: u32,
    next_skip: u32,
    last_error: Option<String>,
}

impl ResyncBackoff {
    pub(super) const fn new() -> Self {
        Self {
            skip_remaining: 0,
            next_skip: 1,
            last_error: None,
        }
    }

    /// Whether a resync has failed and none has succeeded since.
    pub(super) const fn is_failing(&self) -> bool {
        self.last_error.is_some()
    }

    /// Whether this batch may resync; when it may not, it counts as one skipped batch.
    pub(super) const fn permits(&mut self) -> bool {
        if self.skip_remaining == 0 {
            return true;
        }
        self.skip_remaining = self.skip_remaining.saturating_sub(1);
        false
    }

    /// Starts the schedule over, keeping the last error: a structural event may have fixed
    /// what made the queries fail.
    pub(super) const fn restart(&mut self) {
        self.skip_remaining = 0;
        self.next_skip = 1;
    }

    /// Schedules the next attempt after a failure with `error`; true when `error` is not the
    /// one the previous failure had, so it is worth logging.
    pub(super) fn record_failure(&mut self, error: &str) -> bool {
        self.skip_remaining = self.next_skip;
        self.next_skip = self.next_skip.saturating_mul(2).min(MAX_SKIP);
        let is_new = self.last_error.as_deref() != Some(error);
        if is_new {
            self.last_error = Some(error.to_string());
        }
        is_new
    }

    /// Forgets every failure after a success; true when there was one to recover from.
    pub(super) fn record_success(&mut self) -> bool {
        let recovered = self.is_failing();
        *self = Self::new();
        recovered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks `backoff` for a resync that then fails; whether it was let through.
    fn attempt_and_fail(backoff: &mut ResyncBackoff) -> bool {
        let permitted = backoff.permits();
        if permitted {
            backoff.record_failure("boom");
        }
        permitted
    }

    /// The batches, of `batches` consecutive ones, a failing window manager is asked on.
    fn attempts_over(batches: u32) -> Vec<u32> {
        let mut backoff = ResyncBackoff::new();
        (0..batches)
            .filter(|_| attempt_and_fail(&mut backoff))
            .collect()
    }

    #[test]
    fn test_a_fresh_backoff_permits_a_resync() {
        assert!(ResyncBackoff::new().permits());
    }

    #[test]
    fn test_attempts_space_out_by_doubling() {
        // Attempt at batch 0, skip 1, attempt at 2, skip 2, attempt at 5, skip 4, attempt at 10.
        assert_eq!(attempts_over(11), vec![0, 2, 5, 10]);
    }

    #[test]
    fn test_the_skip_is_capped() {
        let attempts = attempts_over(1000);
        let gaps: Vec<u32> = attempts.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert_eq!(gaps.iter().max(), Some(&(MAX_SKIP + 1)));
        assert!(attempts.len() < 30);
    }

    #[test]
    fn test_only_a_new_error_is_worth_logging() {
        let mut backoff = ResyncBackoff::new();
        assert!(backoff.record_failure("a"));
        assert!(!backoff.record_failure("a"));
        assert!(backoff.record_failure("b"));
    }

    #[test]
    fn test_success_resets_the_schedule_and_reports_the_recovery() {
        let mut backoff = ResyncBackoff::new();
        backoff.record_failure("a");
        assert!(backoff.is_failing());
        assert!(backoff.record_success());
        assert_eq!(backoff, ResyncBackoff::new());
        assert!(!backoff.record_success());
    }

    #[test]
    fn test_restart_permits_a_resync_and_keeps_the_last_error() {
        let mut backoff = ResyncBackoff::new();
        backoff.record_failure("a");
        backoff.record_failure("a");
        backoff.restart();
        assert!(backoff.permits());
        assert!(backoff.is_failing());
        backoff.record_failure("a");
        assert!(
            !backoff.permits(),
            "the schedule starts over at one skipped batch"
        );
        assert!(backoff.permits());
    }
}
