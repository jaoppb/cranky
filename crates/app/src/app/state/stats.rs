//! The answer to `module.stats`: the counters of the stats table, with the running modules and the
//! connected outputs the app knows of.

use super::CrankyApp;
use cranky_control::domain::{ErrorCode, ErrorReply, Reply};
use cranky_control::stats::{
    ModuleEntry, ModuleState, MonitorRow, MonitorState, StageStats, StatsAnswer, StatsSource,
    stats_reply,
};
use cranky_events::signals::SignalKind;
use cranky_module_runtime::domain::stats::{
    ModuleStats, MonitorStats, Segment, StatsKey, StatsTable,
};
use cranky_module_runtime::ports::ModuleHandles;
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::Scale;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// The name of `signal` in `refreshes` of the stats, lower case; the stats file of the render
/// pipeline names its signals the same way.
pub(in crate::app) const fn signal_name(signal: SignalKind) -> &'static str {
    match signal {
        SignalKind::Time => "time",
        SignalKind::Hyprland => "hyprland",
        SignalKind::DBus => "dbus",
        SignalKind::Systray => "systray",
        SignalKind::SystrayMenu => "systray_menu",
        SignalKind::Metrics => "metrics",
        SignalKind::Mpris => "mpris",
        SignalKind::Battery => "battery",
        SignalKind::Brightness => "brightness",
        SignalKind::Audio => "audio",
        SignalKind::Notifications => "notifications",
        SignalKind::Bars => "bars",
    }
}

/// Every key `signal` is listed under: its [`signal_name`], and `surfaces` beside `bars` while
/// the bar names are deprecated.
pub(in crate::app) fn signal_names(signal: SignalKind) -> impl Iterator<Item = &'static str> {
    let renamed = matches!(signal, SignalKind::Bars).then_some("surfaces");
    std::iter::once(signal_name(signal)).chain(renamed)
}

/// How long a module is in one stage before the stats call it `in_stage`: past what any healthy
/// stage takes, so the state does not flicker between runs of a busy bar.
const IN_STAGE_AFTER: Duration = if cfg!(test) {
    Duration::from_millis(50)
} else {
    Duration::from_secs(1)
};

/// What the app last said about its modules, which the stats read when the app cannot be asked.
#[derive(Debug, Default)]
struct Modules {
    running: HashSet<StatsKey>,
    dead: HashSet<StatsKey>,
}

/// What answers `module.stats` from any thread: the table the modules write into, the outputs the
/// hub knows of, and the modules the app published last.
///
/// The app republishes the modules whenever they can have changed. A frozen app publishes
/// nothing, so the stats then show what it knew when it froze, with the marks the table keeps
/// live.
#[derive(Debug)]
pub(in crate::app) struct StatsView {
    table: Arc<StatsTable>,
    scales: watch::Receiver<HashMap<MonitorId, Scale>>,
    modules: Mutex<Modules>,
}

impl StatsView {
    /// A view of `table` and of the outputs `scales` lists, with no module published yet.
    pub(in crate::app) fn new(
        table: Arc<StatsTable>,
        scales: watch::Receiver<HashMap<MonitorId, Scale>>,
    ) -> Self {
        Self {
            table,
            scales,
            modules: Mutex::new(Modules::default()),
        }
    }

    /// A view of the stats table and of the outputs the hub of `handles` knows of.
    pub(in crate::app) fn from_handles<Layout, Display, Ui>(
        handles: &ModuleHandles<Layout, Display, Ui>,
    ) -> Self {
        Self::new(
            Arc::clone(handles.stats()),
            handles.hub().monitor_scales_rx(),
        )
    }

    /// Replaces the modules the view reports as running and as dead.
    pub(in crate::app) fn publish(&self, running: HashSet<StatsKey>, dead: HashSet<StatsKey>) {
        let mut modules = self.modules.lock().unwrap_or_else(PoisonError::into_inner);
        *modules = Modules { running, dead };
    }

    /// What an entry is read against now.
    fn context(&self) -> Context {
        let modules = self.modules.lock().unwrap_or_else(PoisonError::into_inner);
        Context {
            now: Instant::now(),
            running: modules.running.clone(),
            dead: modules.dead.clone(),
            outputs: self.scales.borrow().keys().cloned().collect(),
        }
    }

    /// The reply to `module.stats`: the counters of every entry called `name`, or of every entry
    /// when there is no name; the running modules come first, then the largest time spent.
    pub(in crate::app) fn reply(&self, name: Option<&str>) -> Reply {
        let context = self.context();
        let mut entries: Vec<ModuleEntry> = self
            .table
            .entries()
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

impl StatsSource for StatsView {
    fn stats(&self, name: Option<&str>) -> Reply {
        self.reply(name)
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
    /// The state of the module `key`, which has been `in_stage` for the age of `marker`: dead
    /// wins over a long stage, which wins over running, which wins over unloaded.
    fn state_of(&self, key: &StatsKey, marker: Option<Duration>) -> ModuleState {
        if self.dead.contains(key) {
            ModuleState::Dead
        } else if !self.running.contains(key) {
            ModuleState::Unloaded
        } else if marker.is_some_and(|age| age >= IN_STAGE_AFTER) {
            ModuleState::InStage
        } else {
            ModuleState::Running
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
    /// Tells the stats view which modules run and which are dead, as of now.
    pub(super) fn publish_stats_view(&self) {
        let running = self
            .read_model
            .module_keys()
            .values()
            .map(StatsKey::from)
            .collect();
        self.stats_view.publish(running, self.dead.clone());
    }

    /// What answers `module.stats` off the app's own thread.
    pub(crate) fn stats_source(&self) -> Arc<dyn StatsSource> {
        Arc::<StatsView>::clone(&self.stats_view)
    }

    /// The reply to `module.stats`, from what the app holds now.
    pub(super) fn module_stats(&self, name: Option<&str>) -> Reply {
        self.publish_stats_view();
        self.stats_view.reply(name)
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
    let marker = stats
        .in_stage()
        .map(|(stage, began)| (stage, context.now.saturating_duration_since(began)));
    let module_state = context.state_of(key, marker.map(|(_, age)| age));
    let since = context.now.saturating_duration_since(stats.since());
    let entry = ModuleEntry::new(key.to_string(), module_state).with_since_ms(millis(since));
    let entry = match (&entry.state(), marker) {
        (ModuleState::InStage, Some((stage, age))) => entry.with_stage(stage.name(), millis(age)),
        _ => entry,
    };
    let entry = stats
        .refreshes()
        .into_iter()
        .flat_map(|(signal, count)| signal_names(signal).map(move |name| (name, count)))
        .fold(entry, |entry, (name, count)| {
            entry.with_refresh(name, count)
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
        .flat_map(|(segment, stage)| segment.names().map(move |name| (name, stage)))
        .fold(base, |row, (name, stage)| {
            let sampled =
                StageStats::new(stage.count(), micros(stage.total()), micros(stage.max()));
            row.with_stage(name, sampled)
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
