//! What both engines share of `sys.format.time`: the time of the latest `time` signal a module
//! was given, and how it is written.
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_time::{Clock, LocalTime};
use std::sync::{Arc, Mutex};

/// The time `sys.format.time` writes: the latest the module was refreshed with.
#[derive(Debug, Clone, Default)]
pub(in crate::adapters) struct ScriptTime {
    latest: Arc<Mutex<Option<LocalTime>>>,
}

impl ScriptTime {
    /// Keeps the time of `hub` when `changed` says it changed.
    pub(in crate::adapters) fn record(&self, hub: &SignalHub, changed: &[SignalKind]) {
        if changed.contains(&SignalKind::Time) {
            *self.locked() = Some(hub.time_rx().borrow().clone());
        }
    }

    /// The latest time written as `pattern` says, or the system's time now when no `time` signal
    /// has arrived yet, so a script has a time to show before the first one.
    pub(in crate::adapters) fn format(&self, pattern: &str) -> String {
        let recorded = self.locked().clone();
        recorded
            .unwrap_or_else(|| Clock::new().now())
            .format(pattern)
    }

    /// The instant `unix_seconds` written as `pattern` says, in the zone of the latest time (the
    /// system's before the first `time` signal).
    pub(in crate::adapters) fn format_at(&self, pattern: &str, unix_seconds: i64) -> String {
        let recorded = self.locked().clone();
        recorded
            .unwrap_or_else(|| Clock::new().now())
            .at_second(unix_seconds)
            .format(pattern)
    }

    /// The slot, even when a holder panicked.
    fn locked(&self) -> std::sync::MutexGuard<'_, Option<LocalTime>> {
        self.latest
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::Config;

    #[test]
    fn test_the_latest_recorded_time_is_written_and_only_a_time_change_records() {
        let hub = SignalHub::new(Config::default());
        let time = ScriptTime::default();
        hub.time_tx().send(LocalTime::utc(1_785_249_045)).unwrap();
        time.record(&hub, &[SignalKind::Hyprland]);
        assert_ne!(time.format("%Y-%m-%d %T"), "2026-07-28 14:30:45");
        time.record(&hub, &[SignalKind::Time]);
        assert_eq!(time.format("%Y-%m-%d %T"), "2026-07-28 14:30:45");
        hub.time_tx().send(LocalTime::utc(1_785_249_046)).unwrap();
        assert_eq!(time.format("%S"), "45");
    }

    #[test]
    fn test_another_instant_is_written_in_the_zone_of_the_latest_time() {
        let hub = SignalHub::new(Config::default());
        let time = ScriptTime::default();
        hub.time_tx().send(LocalTime::utc(1_785_249_045)).unwrap();
        time.record(&hub, &[SignalKind::Time]);
        assert_eq!(
            time.format_at("%Y-%m-%d %T", 86_400 + 61),
            "1970-01-02 00:01:01"
        );
    }

    #[test]
    fn test_before_any_signal_the_system_time_is_written() {
        let year = ScriptTime::default().format("%Y");
        assert!(year.parse::<i64>().unwrap() >= 2026);
    }
}
