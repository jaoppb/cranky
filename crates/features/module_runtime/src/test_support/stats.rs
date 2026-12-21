//! Writes into a stats entry from outside the crate, which the entry's own methods do not allow.
use crate::domain::stats::{ModuleStats, PassEnd, PassTimings};
use cranky_events::signals::SignalKind;
use cranky_primitives::MonitorId;

/// Records one pass of `monitor` that ended as `end`, with the `timings` it measured, as the
/// render pipeline does.
pub fn record_pass(stats: &ModuleStats, monitor: &MonitorId, timings: (&PassTimings, PassEnd)) {
    match timings.1 {
        PassEnd::Skipped => stats.record_skipped(monitor, timings.0),
        PassEnd::Rendered => stats.record_rendered(monitor, timings.0),
    }
}

/// Records one refresh caused by `signals`, as the module's event loop does.
pub fn record_refresh(stats: &ModuleStats, signals: &[SignalKind]) {
    stats.record_refresh(signals);
}
