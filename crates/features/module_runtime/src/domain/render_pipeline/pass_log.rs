//! The debug line of one render pass.
use crate::domain::stats::{PassEnd, PassTimings, Segment};
use cranky_primitives::MonitorId;

/// Where a pass ran, named in its debug line.
#[derive(Debug, Clone, Copy)]
pub(super) struct PassSite<'a> {
    module: &'a str,
    monitor: &'a MonitorId,
}

/// The microseconds of `segment` in `pass`, `None` when the pass did not run it.
fn micros(pass: &PassTimings, segment: Segment) -> Option<u128> {
    pass.get(segment).map(|took| took.as_micros())
}

impl<'a> PassSite<'a> {
    pub(super) const fn new(module: &'a str, monitor: &'a MonitorId) -> Self {
        Self { module, monitor }
    }

    /// Logs, at debug, the line of a pass that ended as `end`: the time of each stage it ran,
    /// four for a pass that painted, three when nothing was painted, two for a skipped one.
    pub(super) fn log(self, pass: &PassTimings, end: PassEnd) {
        match end {
            PassEnd::Skipped => self.log_skipped(pass),
            PassEnd::Rendered => self.log_rendered(pass),
        }
    }

    /// Logs the line of a pass the differ stopped, with the two stages it ran.
    ///
    /// Kept out of line to keep its caller under `cognitive_complexity`.
    fn log_skipped(self, pass: &PassTimings) {
        tracing::debug!(
            module = self.module,
            monitor = %self.monitor,
            script_us = micros(pass, Segment::Script),
            diff_us = micros(pass, Segment::Diff),
            "render skipped"
        );
    }

    /// Logs the line of a pass that went past the differ, with every stage it ran.
    ///
    /// Kept out of line to keep its caller under `cognitive_complexity`.
    fn log_rendered(self, pass: &PassTimings) {
        tracing::debug!(
            module = self.module,
            monitor = %self.monitor,
            script_us = micros(pass, Segment::Script),
            diff_us = micros(pass, Segment::Diff),
            layout_us = micros(pass, Segment::Layout),
            paint_us = micros(pass, Segment::Paint),
            "rendered"
        );
    }
}
