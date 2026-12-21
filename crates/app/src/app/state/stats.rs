//! The answer to `module.stats`: the counters of the stats table, with the running modules and the
//! connected outputs the app knows of.

use super::CrankyApp;
use cranky_control::domain::{ErrorCode, ErrorReply, Reply};
use cranky_control::stats::{
    ModuleEntry, ModuleState, MonitorRow, MonitorState, StageStats, StatsAnswer, stats_reply,
};
use cranky_events::signals::SignalKind;
use cranky_module_runtime::domain::stats::{ModuleStats, MonitorStats, Segment, StatsKey};
use cranky_primitives::MonitorId;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// The name of `signal` in `refreshes` of the stats, lower case; the stats file of the render
/// pipeline names its signals the same way.
pub(in crate::app) const fn signal_name(signal: SignalKind) -> &'static str {
    match signal {
        SignalKind::Time => "time",
        SignalKind::Hyprland => "hyprland",
        SignalKind::DBus => "dbus",
        SignalKind::Systray => "systray",
        SignalKind::Metrics => "metrics",
        SignalKind::Mpris => "mpris",
        SignalKind::Battery => "battery",
        SignalKind::Brightness => "brightness",
        SignalKind::Bars => "bars",
    }
}

/// What a stats entry is read against: when the bar answers, the modules that run and the
/// outputs that are connected.
struct Context {
    now: Instant,
    running: HashSet<StatsKey>,
    outputs: HashSet<MonitorId>,
    dead: HashSet<StatsKey>,
}

impl Context {
    /// The state of the module `key`: dead wins over running, which wins over unloaded.
    fn state_of(&self, key: &StatsKey) -> ModuleState {
        if self.dead.contains(key) {
            ModuleState::Dead
        } else if self.running.contains(key) {
            ModuleState::Running
        } else {
            ModuleState::Unloaded
        }
    }
}

impl<
    R: cranky_module_runtime::ports::ModuleRegistryPort<F, LS, DS, US, Snd> + 'static,
    F: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
    Snd: cranky_module_runtime::ports::LayoutSender + 'static,
> CrankyApp<R, F, LS, DS, US, Snd>
{
    /// The reply to `module.stats`: the counters of every entry called `name`, or of every entry
    /// when there is no name; the running modules come first, then the largest time spent.
    pub(super) fn module_stats(&self, name: Option<&str>) -> Reply {
        let context = Context {
            now: Instant::now(),
            running: self
                .read_model
                .module_keys()
                .values()
                .map(StatsKey::from)
                .collect(),
            outputs: self.known_outputs().into_iter().collect(),
            dead: self.dead.clone(),
        };
        let table = self.deps.handles().stats().entries();
        let mut entries: Vec<ModuleEntry> = table
            .iter()
            .filter(|(key, _)| name.is_none_or(|wanted| key.module().as_str() == wanted))
            .map(|(key, stats)| entry_of(key, stats, &context))
            .collect();
        if let Some(wanted) = name.filter(|_| entries.is_empty()) {
            return Err(ErrorReply::new(
                ErrorCode::UnknownModule,
                format!("no module called {wanted:?} has stats"),
            ));
        }
        entries.sort_by(|left, right| order(left).cmp(&order(right)));
        stats_reply(StatsAnswer::new(entries), name)
    }
}

/// What sorts an entry: running ones first, then the largest time, then the name.
fn order(entry: &ModuleEntry) -> (bool, std::cmp::Reverse<u64>, &str) {
    (
        !entry.state().is_running(),
        std::cmp::Reverse(entry.total_us()),
        entry.module(),
    )
}

/// The entry of `key` with its counters as of `context`.
fn entry_of(key: &StatsKey, stats: &ModuleStats, context: &Context) -> ModuleEntry {
    let module_state = context.state_of(key);
    let since = context.now.saturating_duration_since(stats.since());
    let entry = ModuleEntry::new(key.to_string(), module_state).with_since_ms(millis(since));
    let entry = stats
        .refreshes()
        .into_iter()
        .fold(entry, |entry, (signal, count)| {
            entry.with_refresh(signal_name(signal), count)
        });
    let entry = stats
        .script_errors()
        .into_iter()
        .fold(entry, |entry, (kind, count)| {
            entry.with_script_error(kind.name(), count)
        });
    with_rows(entry, stats, context)
}

/// `entry` with a row for every output `stats` has one of, connected or not as of `context`.
fn with_rows(entry: ModuleEntry, stats: &ModuleStats, context: &Context) -> ModuleEntry {
    stats
        .snapshot()
        .iter()
        .fold(entry, |entry, (monitor, row)| {
            let output_state = if context.outputs.contains(monitor) {
                MonitorState::Connected
            } else {
                MonitorState::Disconnected
            };
            entry.with_monitor(monitor.as_str(), row_of(row, output_state, context.now))
        })
}

/// The row of one output, `state` and as old as `now` makes it; a stage nothing sampled has no
/// key.
fn row_of(row: &MonitorStats, state: MonitorState, now: Instant) -> MonitorRow {
    let age =
        |moment: Option<Instant>| moment.map(|since| millis(now.saturating_duration_since(since)));
    let base = MonitorRow::new(row.renders(), row.skipped())
        .with_state(state)
        .with_ages(age(row.last_render()), age(row.last_change()));
    Segment::ALL
        .into_iter()
        .map(|segment| (segment, row.segment(segment)))
        .filter(|(_, stage)| stage.count() > 0)
        .fold(base, |row, (segment, stage)| {
            let sampled =
                StageStats::new(stage.count(), micros(stage.total()), micros(stage.max()));
            row.with_stage(segment.name(), sampled)
        })
}

/// `duration` in whole microseconds, saturating.
fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

/// `duration` in whole milliseconds, saturating.
fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}
