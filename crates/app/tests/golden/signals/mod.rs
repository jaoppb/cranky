//! The fake signals of the matrix. Nothing here comes from this machine: the names, readings and
//! times are all made up.

pub mod desktop;
pub mod media;
pub mod metrics;
pub mod notifications;
pub mod power;
pub mod tray;

use cranky_events::signals::{SignalHub, SignalKind};

/// 2026-10-15 09:05:07 UTC, a Thursday.
const NOW: i64 = 1_792_055_107;

/// Publishes the time, which every case has.
pub(crate) fn publish_time(hub: &SignalHub) {
    hub.time_tx().send_replace(cranky_time::LocalTime::utc(NOW));
}

/// A case with no signal but the time.
pub(crate) const fn nothing(_: &SignalHub) -> Vec<SignalKind> {
    Vec::new()
}
