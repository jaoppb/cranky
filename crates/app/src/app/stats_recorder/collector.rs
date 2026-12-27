//! The deltas: what each entry of the stats table did since the last time it was read.
//!
//! The table only holds totals that never go back, so the collector keeps the totals it saw at
//! the baseline and subtracts. Nothing here reads a clock or touches a file.
use super::line::{Line, Row, Stage};
use super::moment::Moment;
use crate::app::state::stats::signal_names;
use cranky_module_runtime::domain::stats::{
    ModuleStats, MonitorStats, Segment, StatsKey, StatsTable,
};
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

/// The totals of one output, as the table holds them.
#[derive(Debug, Clone, Default)]
struct RowTotals {
    renders: u64,
    skipped: u64,
    stages: BTreeMap<&'static str, (u64, Duration)>,
}

impl RowTotals {
    fn read(row: &MonitorStats) -> Self {
        let stages = Segment::ALL
            .into_iter()
            .map(|segment| (segment, row.segment(segment)))
            .filter(|(_, stage)| stage.count() > 0)
            .flat_map(|(segment, stage)| {
                let totals = (stage.count(), stage.total());
                segment.names().map(move |name| (name, totals))
            })
            .collect();
        Self {
            renders: row.renders(),
            skipped: row.skipped(),
            stages,
        }
    }

    /// What this output did since `previous`, `None` when nothing.
    fn since(&self, previous: &Self) -> Option<Row> {
        let row = Row {
            renders: nonzero(self.renders.saturating_sub(previous.renders)),
            skipped: nonzero(self.skipped.saturating_sub(previous.skipped)),
            stages: self.stages_since(previous),
        };
        (!row.is_idle()).then_some(row)
    }

    fn stages_since(&self, previous: &Self) -> BTreeMap<&'static str, Stage> {
        self.stages
            .iter()
            .filter_map(|(name, now)| stage_since(name, *now, previous))
            .collect()
    }
}

/// What the stage `name`, which stands at `now` as (count, total), did since `previous`.
fn stage_since(
    name: &'static str,
    now: (u64, Duration),
    previous: &RowTotals,
) -> Option<(&'static str, Stage)> {
    let (before_count, before_total) = previous.stages.get(name).copied().unwrap_or_default();
    let count = now.0.saturating_sub(before_count);
    let total_us = micros(now.1.saturating_sub(before_total));
    (count > 0).then_some((name, Stage { count, total_us }))
}

/// `count` as a count worth writing: `None` for zero.
const fn nonzero(count: u64) -> Option<u64> {
    if count == 0 { None } else { Some(count) }
}

/// What each of `now` counted since `before`, leaving out what did not move.
fn counted_since(
    now: &BTreeMap<&'static str, u64>,
    before: &BTreeMap<&'static str, u64>,
) -> BTreeMap<&'static str, u64> {
    now.iter()
        .filter_map(|(name, count)| {
            let earlier = before.get(name).copied().unwrap_or_default();
            nonzero(count.saturating_sub(earlier)).map(|delta| (*name, delta))
        })
        .collect()
}

/// `duration` in whole microseconds, saturating.
fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

/// The totals of one entry: refreshes per signal, script errors per kind and one row per output.
#[derive(Debug, Clone, Default)]
struct Totals {
    refreshes: BTreeMap<&'static str, u64>,
    script_errors: BTreeMap<&'static str, u64>,
    rows: BTreeMap<String, RowTotals>,
}

impl Totals {
    fn read(stats: &ModuleStats) -> Self {
        Self {
            refreshes: stats
                .refreshes()
                .into_iter()
                .flat_map(|(signal, count)| signal_names(signal).map(move |name| (name, count)))
                .collect(),
            script_errors: stats
                .script_errors()
                .into_iter()
                .map(|(kind, count)| (kind.name(), count))
                .collect(),
            rows: stats
                .snapshot()
                .iter()
                .map(|(monitor, row)| (monitor.as_str().to_owned(), RowTotals::read(row)))
                .collect(),
        }
    }

    /// What the entry did since `previous`, written into `line`.
    fn since(&self, previous: &Self, mut line: Line) -> Line {
        line.refreshes = counted_since(&self.refreshes, &previous.refreshes);
        line.script_errors = counted_since(&self.script_errors, &previous.script_errors);
        let empty = RowTotals::default();
        line.monitors = self
            .rows
            .iter()
            .filter_map(|(monitor, row)| {
                let before = previous.rows.get(monitor).unwrap_or(&empty);
                row.since(before).map(|delta| (monitor.clone(), delta))
            })
            .collect();
        line
    }
}

/// The baseline of one recording and the moment it was taken.
#[derive(Debug)]
pub(super) struct Collector {
    since: Moment,
    totals: HashMap<StatsKey, Totals>,
}

impl Collector {
    /// A collector whose baseline is the table as it is `now`: nothing before it is ever
    /// written.
    pub(super) fn start(table: &StatsTable, now: Moment) -> Self {
        Self {
            since: now,
            totals: read_table(table),
        }
    }

    /// The moment the current interval began.
    pub(super) const fn since(&self) -> Moment {
        self.since
    }

    /// The lines of the interval that ends `now`, one per entry that did something, ordered by
    /// module, and a new interval that begins `now`. An entry the baseline never saw counts
    /// from zero.
    pub(super) fn collect(&mut self, table: &StatsTable, now: Moment) -> Vec<Line> {
        let current = read_table(table);
        let (start, length) = (self.since.wall(), now.seconds_since(self.since));
        let nothing = Totals::default();
        let mut keys: Vec<&StatsKey> = current.keys().collect();
        keys.sort_by_key(std::string::ToString::to_string);
        let lines = keys
            .into_iter()
            .map(|key| {
                let line = Line::new(start, length, key.to_string());
                let before = self.totals.get(key).unwrap_or(&nothing);
                current.get(key).unwrap_or(&nothing).since(before, line)
            })
            .filter(|line| !line.is_idle())
            .collect();
        self.since = now;
        self.totals = current;
        lines
    }
}

fn read_table(table: &StatsTable) -> HashMap<StatsKey, Totals> {
    table
        .entries()
        .into_iter()
        .map(|(key, stats)| (key, Totals::read(&stats)))
        .collect()
}
