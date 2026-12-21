//! One `<bar>/<module>` entry: a row per output, behind one lock.
use super::pass::{PassEnd, PassTimings};
use super::rows::MonitorStats;
use super::script_error::ScriptErrorKind;
use super::segment::Segment;
use super::stage::{Marker, Stage, StageGuard};
use cranky_events::signals::SignalKind;
use cranky_primitives::MonitorId;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The numbers of every copy of one module name, summed, one row per output.
///
/// The lock is held only to write or copy rows, never while a script, a layout or a paint runs,
/// and a poisoned lock is recovered, so a panicked module never blocks the stats.
#[derive(Debug)]
pub struct ModuleStats {
    since: Instant,
    rows: Mutex<HashMap<MonitorId, MonitorStats>>,
    refreshes: Mutex<HashMap<SignalKind, u64>>,
    script_errors: Mutex<[u64; 4]>,
    stage: Mutex<Option<Marker>>,
}

impl Default for ModuleStats {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleStats {
    /// An entry with no row yet, whose age runs from now.
    #[must_use]
    pub fn new() -> Self {
        Self {
            since: Instant::now(),
            rows: Mutex::new(HashMap::new()),
            refreshes: Mutex::new(HashMap::new()),
            script_errors: Mutex::new([0; 4]),
            stage: Mutex::new(None),
        }
    }

    /// When the name was first spawned.
    #[must_use]
    pub const fn since(&self) -> Instant {
        self.since
    }

    /// Marks the module as in `stage` until the guard is dropped. The lock is held for the swap
    /// alone, never while the stage runs.
    pub fn enter(self: &Arc<Self>, stage: Stage) -> StageGuard {
        let previous = self
            .stage
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace((stage, Instant::now()));
        StageGuard::new(Arc::clone(self), previous)
    }

    /// The stage the module is in and when it began, or `None` between stages.
    #[must_use]
    pub fn in_stage(&self) -> Option<(Stage, Instant)> {
        *self.stage.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn set_marker(&self, marker: Option<Marker>) {
        *self.stage.lock().unwrap_or_else(PoisonError::into_inner) = marker;
    }

    /// An owned copy of the rows, consistent with each other.
    #[must_use]
    pub fn snapshot(&self) -> HashMap<MonitorId, MonitorStats> {
        self.rows().clone()
    }

    /// An owned copy of how many times the script was refreshed for each signal; a signal that
    /// never woke it has no key.
    #[must_use]
    pub fn refreshes(&self) -> HashMap<SignalKind, u64> {
        self.refreshes_lock().clone()
    }

    /// Counts one refresh for each of `signals`; an empty slice counts nothing.
    pub(crate) fn record_refresh(&self, signals: &[SignalKind]) {
        for signal in signals {
            self.refreshes_lock()
                .entry(*signal)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
        }
    }

    /// Counts one failed script call of `kind`, saturating.
    pub fn record_script_error(&self, kind: ScriptErrorKind) {
        let mut counts = self
            .script_errors
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = counts.get_mut(kind.index()) {
            *count = count.saturating_add(1);
        }
    }

    /// How many script calls failed, by kind; a kind that never failed is left out.
    #[must_use]
    pub fn script_errors(&self) -> Vec<(ScriptErrorKind, u64)> {
        let counts = *self
            .script_errors
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        ScriptErrorKind::ALL
            .into_iter()
            .zip(counts)
            .filter(|(_, count)| *count > 0)
            .collect()
    }

    fn refreshes_lock(&self) -> MutexGuard<'_, HashMap<SignalKind, u64>> {
        self.refreshes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes a pass on `monitor` that the differ stopped, with its segments, in one lock.
    pub(crate) fn record_skipped(&self, monitor: &MonitorId, pass: &PassTimings) {
        self.write_row(monitor, |row| row.record_pass(pass, PassEnd::Skipped));
    }

    /// Writes a pass on `monitor` that went past the differ, with its segments, in one lock.
    pub(crate) fn record_rendered(&self, monitor: &MonitorId, pass: &PassTimings) {
        self.write_row(monitor, |row| row.record_pass(pass, PassEnd::Rendered));
    }

    /// Writes one sample of floating content painted on `monitor`, which is not a pass of its own:
    /// the render count and the timestamps stay as they are.
    pub(crate) fn record_floating_paint(&self, monitor: &MonitorId, duration: Duration) {
        self.write_row(monitor, |row| {
            row.record_segment(Segment::Paint, duration);
            row.record_segment(Segment::PaintFloating, duration);
        });
    }

    fn rows(&self) -> MutexGuard<'_, HashMap<MonitorId, MonitorStats>> {
        self.rows.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `write` on the row of `monitor`, made when the output is first seen; an existing row
    /// costs no clone of the output's name.
    fn write_row(&self, monitor: &MonitorId, write: impl FnOnce(&mut MonitorStats)) {
        let mut rows = self.rows();
        if let Some(row) = rows.get_mut(monitor) {
            write(row);
            return;
        }
        let mut row = MonitorStats::default();
        write(&mut row);
        rows.insert(monitor.clone(), row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const MILLI: Duration = Duration::from_millis(1);

    fn monitor(name: &str) -> MonitorId {
        MonitorId::new(name)
    }

    fn row(stats: &ModuleStats, name: &str) -> MonitorStats {
        stats.snapshot().remove(&monitor(name)).unwrap()
    }

    #[test]
    fn test_a_refresh_moves_only_the_counts_of_its_signals() {
        let stats = ModuleStats::new();
        stats.record_refresh(&[SignalKind::Time]);
        stats.record_refresh(&[SignalKind::Time, SignalKind::Hyprland]);
        stats.record_refresh(&[]);
        let refreshes = stats.refreshes();
        assert_eq!(refreshes.get(&SignalKind::Time), Some(&2));
        assert_eq!(refreshes.get(&SignalKind::Hyprland), Some(&1));
        assert_eq!(refreshes.len(), 2);
    }

    #[test]
    fn test_a_script_error_moves_only_the_count_of_its_kind() {
        let stats = ModuleStats::new();
        assert_eq!(stats.script_errors().len(), 0);
        stats.record_script_error(ScriptErrorKind::Render);
        stats.record_script_error(ScriptErrorKind::Render);
        stats.record_script_error(ScriptErrorKind::Callback);
        assert_eq!(
            stats.script_errors(),
            [(ScriptErrorKind::Render, 2), (ScriptErrorKind::Callback, 1)]
        );
    }

    #[test]
    fn test_a_script_error_count_at_its_maximum_stays_there() {
        let stats = ModuleStats::new();
        *stats.script_errors.lock().unwrap() = [u64::MAX; 4];
        stats.record_script_error(ScriptErrorKind::Init);
        assert_eq!(stats.script_errors()[0], (ScriptErrorKind::Init, u64::MAX));
    }

    #[test]
    fn test_a_skipped_pass_counts_a_render_and_a_skip_and_leaves_last_change() {
        let stats = ModuleStats::new();
        let pass = PassTimings::default()
            .with(Segment::Script, MILLI)
            .with(Segment::Diff, MILLI);
        stats.record_skipped(&monitor("DP-1"), &pass);
        let row = row(&stats, "DP-1");
        assert_eq!((row.renders(), row.skipped()), (1, 1));
        assert!(row.last_render().is_some());
        assert!(row.last_change().is_none());
        for segment in Segment::ALL {
            let expected = u64::from(matches!(segment, Segment::Script | Segment::Diff));
            assert_eq!(row.segment(segment).count(), expected, "{}", segment.name());
        }
    }

    #[test]
    fn test_a_rendered_pass_sets_both_timestamps_and_no_skip() {
        let stats = ModuleStats::new();
        stats.record_rendered(&monitor("DP-1"), &PassTimings::default());
        let row = row(&stats, "DP-1");
        assert_eq!((row.renders(), row.skipped()), (1, 0));
        assert!(row.last_render().is_some());
        assert!(row.last_change().is_some());
    }

    #[test]
    fn test_total_is_the_sum_and_max_the_largest_sample() {
        let stats = ModuleStats::new();
        for millis in [3, 9, 5] {
            let pass = PassTimings::default().with(Segment::Layout, MILLI * millis);
            stats.record_rendered(&monitor("DP-1"), &pass);
        }
        let layout = row(&stats, "DP-1").segment(Segment::Layout);
        assert_eq!(layout.count(), 3);
        assert_eq!(layout.total(), MILLI * 17);
        assert_eq!(layout.max(), MILLI * 9);
    }

    #[test]
    fn test_a_sub_microsecond_sample_is_not_truncated_away() {
        let stats = ModuleStats::new();
        let pass = PassTimings::default().with(Segment::Diff, Duration::from_nanos(400));
        stats.record_rendered(&monitor("DP-1"), &pass);
        stats.record_rendered(&monitor("DP-1"), &pass);
        let diff = row(&stats, "DP-1").segment(Segment::Diff);
        assert_eq!(diff.total(), Duration::from_nanos(800));
    }

    #[test]
    fn test_a_child_is_inside_its_parent_when_the_pass_measures_it_so() {
        let stats = ModuleStats::new();
        let pass = PassTimings::default()
            .with(Segment::Layout, MILLI * 10)
            .with(Segment::LayoutStyles, MILLI * 3)
            .with(Segment::LayoutTree, MILLI * 4);
        stats.record_rendered(&monitor("DP-1"), &pass);
        let row = row(&stats, "DP-1");
        let children =
            row.segment(Segment::LayoutStyles).total() + row.segment(Segment::LayoutTree).total();
        assert!(row.segment(Segment::Layout).total() >= children);
    }

    #[test]
    fn test_floating_paint_moves_paint_and_paint_floating_only() {
        let stats = ModuleStats::new();
        stats.record_floating_paint(&monitor("DP-1"), MILLI);
        let row = row(&stats, "DP-1");
        assert_eq!((row.renders(), row.skipped()), (0, 0));
        assert!(row.last_render().is_none());
        for segment in Segment::ALL {
            let expected = u64::from(matches!(segment, Segment::Paint | Segment::PaintFloating));
            assert_eq!(row.segment(segment).count(), expected, "{}", segment.name());
        }
    }

    #[test]
    fn test_rows_are_per_output() {
        let stats = ModuleStats::new();
        stats.record_rendered(&monitor("DP-1"), &PassTimings::default());
        assert!(!stats.snapshot().contains_key(&monitor("DP-2")));
        stats.record_skipped(&monitor("DP-2"), &PassTimings::default());
        assert_eq!(row(&stats, "DP-1").renders(), 1);
        assert_eq!(row(&stats, "DP-2").skipped(), 1);
    }

    #[test]
    fn test_a_poisoned_lock_is_recovered() {
        let stats = Arc::new(ModuleStats::new());
        let poisoner = Arc::clone(&stats);
        let _ = std::thread::spawn(move || {
            let _guard = poisoner.rows.lock().unwrap();
            panic!("a module panicked while its stats were locked");
        })
        .join();
        stats.record_rendered(&monitor("DP-1"), &PassTimings::default());
        assert_eq!(row(&stats, "DP-1").renders(), 1);
    }

    #[test]
    fn test_the_entry_and_the_table_can_be_shared_between_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<ModuleStats>();
        assert_send_sync::<super::super::table::StatsTable>();
    }
}
