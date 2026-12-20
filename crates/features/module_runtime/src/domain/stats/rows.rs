//! The numbers kept for one output of one entry.
use super::pass::{PassEnd, PassTimings};
use super::segment::Segment;
use std::time::{Duration, Instant};

/// How often a segment ran, for how long in all, and its longest run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SegmentStats {
    count: u64,
    total: Duration,
    max: Duration,
}

impl SegmentStats {
    /// Counts one run of `duration`; every number saturates instead of wrapping.
    pub(super) fn record(&mut self, duration: Duration) {
        self.count = self.count.saturating_add(1);
        self.total = self.total.saturating_add(duration);
        self.max = self.max.max(duration);
    }

    /// How many runs were measured.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// The time of all the runs together.
    #[must_use]
    pub const fn total(&self) -> Duration {
        self.total
    }

    /// The longest single run, over the whole life of the entry.
    #[must_use]
    pub const fn max(&self) -> Duration {
        self.max
    }
}

/// One row: the render passes of one output of one entry and what each segment of them cost.
#[derive(Debug, Clone, Default)]
pub struct MonitorStats {
    renders: u64,
    skipped: u64,
    last_render: Option<Instant>,
    last_change: Option<Instant>,
    segments: [SegmentStats; 9],
}

impl MonitorStats {
    /// Counts the pass whose measurements are `pass` and which ended as `end`.
    pub(super) fn record_pass(&mut self, pass: &PassTimings, end: PassEnd) {
        let now = Instant::now();
        self.renders = self.renders.saturating_add(1);
        self.last_render = Some(now);
        match end {
            PassEnd::Skipped => self.skipped = self.skipped.saturating_add(1),
            PassEnd::Rendered => self.last_change = Some(now),
        }
        let measured = Segment::ALL
            .into_iter()
            .filter_map(|segment| pass.get(segment).map(|duration| (segment, duration)));
        for (segment, duration) in measured {
            self.record_segment(segment, duration);
        }
    }

    /// Counts one run of `segment` that took `duration`.
    pub(super) fn record_segment(&mut self, segment: Segment, duration: Duration) {
        if let Some(stats) = self.segments.get_mut(segment.index()) {
            stats.record(duration);
        }
    }

    /// The numbers of `segment`.
    #[must_use]
    pub fn segment(&self, segment: Segment) -> SegmentStats {
        self.segments
            .get(segment.index())
            .copied()
            .unwrap_or_default()
    }

    /// How many passes ran the script's `render()` on this output.
    #[must_use]
    pub const fn renders(&self) -> u64 {
        self.renders
    }

    /// How many of them the differ stopped, so nothing was laid out or painted.
    #[must_use]
    pub const fn skipped(&self) -> u64 {
        self.skipped
    }

    /// When the last pass ran, skipped or not.
    #[must_use]
    pub const fn last_render(&self) -> Option<Instant> {
        self.last_render
    }

    /// When the last pass that went past the differ ran.
    #[must_use]
    pub const fn last_change(&self) -> Option<Instant> {
        self.last_change
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_segment_total_and_max_saturate_instead_of_wrapping() {
        let mut stats = SegmentStats::default();
        stats.record(Duration::MAX);
        stats.record(Duration::from_millis(1));
        assert_eq!(stats.total(), Duration::MAX);
        assert_eq!(stats.max(), Duration::MAX);
        assert_eq!(stats.count(), 2);
    }

    #[test]
    fn test_a_count_at_its_maximum_stays_there() {
        let mut stats = SegmentStats {
            count: u64::MAX,
            ..SegmentStats::default()
        };
        stats.record(Duration::ZERO);
        assert_eq!(stats.count(), u64::MAX);
        let mut row = MonitorStats {
            renders: u64::MAX,
            skipped: u64::MAX,
            ..MonitorStats::default()
        };
        row.record_pass(&PassTimings::default(), PassEnd::Skipped);
        assert_eq!((row.renders(), row.skipped()), (u64::MAX, u64::MAX));
    }
}
