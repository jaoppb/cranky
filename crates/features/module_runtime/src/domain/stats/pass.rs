//! The measurements of one render pass, collected before they are written in one go.
use super::segment::Segment;
use std::time::Duration;

/// How a pass ended: stopped by the differ, or carried on to a layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassEnd {
    /// Nothing changed, so no layout or paint ran.
    Skipped,
    /// The pass went past the differ, whether or not its layout succeeded.
    Rendered,
}

/// The time of each segment a pass ran, at most one per segment; a segment the pass did not run
/// has none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PassTimings {
    durations: [Option<Duration>; 9],
}

impl PassTimings {
    /// These timings with `segment` measured as `duration`.
    #[must_use]
    pub fn with(mut self, segment: Segment, duration: Duration) -> Self {
        self.set(segment, duration);
        self
    }

    /// Measures `segment` as `duration`.
    pub fn set(&mut self, segment: Segment, duration: Duration) {
        if let Some(slot) = self.durations.get_mut(segment.index()) {
            *slot = Some(duration);
        }
    }

    /// The time of `segment`, `None` when the pass did not run it.
    #[must_use]
    pub fn get(&self, segment: Segment) -> Option<Duration> {
        self.durations.get(segment.index()).copied().flatten()
    }
}
