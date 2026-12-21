//! What a bar answers `cranky module stats` with: the counters of every module, as the wire and
//! `--json` both carry them.
//!
//! Durations are integers named `*_us` and ages `*_ms`. A state or a stage this version does not
//! know is kept as the text the bar sent, so a newer bar's answer still reads.
use std::collections::BTreeMap;

mod json;
mod reply;

pub use reply::stats_reply;

/// Whether a module has a running task: `running`, `unloaded` or `dead`, or the text of a state a
/// newer bar knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleState {
    /// At least one task of the module is alive.
    Running,
    /// The module has counters but no task, because the config dropped it.
    Unloaded,
    /// At least one copy of the module panicked since its last reload; wins over the others.
    Dead,
    /// A state this version does not know, as the bar spelled it.
    Other(String),
}

impl ModuleState {
    /// The state as the wire spells it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Running => "running",
            Self::Unloaded => "unloaded",
            Self::Dead => "dead",
            Self::Other(text) => text,
        }
    }

    /// The state a wire `text` names.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        match text {
            "running" => Self::Running,
            "unloaded" => Self::Unloaded,
            "dead" => Self::Dead,
            other => Self::Other(other.to_owned()),
        }
    }

    /// Whether the module is running, which is what sorts it first.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }
}

/// Whether the output a row counts is still connected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorState {
    /// The output is connected; the wire has no `state` key then.
    Connected,
    /// The output is gone; its counters stay.
    Disconnected,
    /// A state this version does not know, as the bar spelled it.
    Other(String),
}

impl MonitorState {
    /// The state as the wire spells it; `None` for a connected output, which has no key.
    #[must_use]
    pub fn written(&self) -> Option<&str> {
        match self {
            Self::Connected => None,
            Self::Disconnected => Some("disconnected"),
            Self::Other(text) => Some(text),
        }
    }

    /// The state a wire `text` names.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        match text {
            "disconnected" => Self::Disconnected,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// The samples of one stage of a render pass on one output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StageStats {
    count: u64,
    total_us: u64,
    max_us: u64,
}

impl StageStats {
    /// A stage sampled `count` times, `total_us` microseconds in all, the longest `max_us`.
    #[must_use]
    pub const fn new(count: u64, total_us: u64, max_us: u64) -> Self {
        Self {
            count,
            total_us,
            max_us,
        }
    }

    /// How many samples were taken.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// The sum of the samples, in microseconds.
    #[must_use]
    pub const fn total_us(&self) -> u64 {
        self.total_us
    }

    /// The longest sample, in microseconds.
    #[must_use]
    pub const fn max_us(&self) -> u64 {
        self.max_us
    }
}

/// The counters of one module on one output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorRow {
    state: MonitorState,
    renders: u64,
    skipped: u64,
    last_render_age_ms: Option<u64>,
    last_change_age_ms: Option<u64>,
    stages: BTreeMap<String, StageStats>,
}

impl MonitorRow {
    /// A connected output's row of `renders` passes, `skipped` of which changed nothing, with no
    /// ages and no stages.
    #[must_use]
    pub const fn new(renders: u64, skipped: u64) -> Self {
        Self {
            state: MonitorState::Connected,
            renders,
            skipped,
            last_render_age_ms: None,
            last_change_age_ms: None,
            stages: BTreeMap::new(),
        }
    }

    /// The same row, for an output in `state`.
    #[must_use]
    pub fn with_state(mut self, state: MonitorState) -> Self {
        self.state = state;
        self
    }

    /// The same row, with the age of the last pass and of the last pass that changed the output.
    #[must_use]
    pub const fn with_ages(
        mut self,
        last_render_ms: Option<u64>,
        last_change_ms: Option<u64>,
    ) -> Self {
        self.last_render_age_ms = last_render_ms;
        self.last_change_age_ms = last_change_ms;
        self
    }

    /// The same row, with the samples of the stage called `name`.
    #[must_use]
    pub fn with_stage(mut self, name: impl Into<String>, stats: StageStats) -> Self {
        self.stages.insert(name.into(), stats);
        self
    }

    /// Whether the output is connected.
    #[must_use]
    pub const fn state(&self) -> &MonitorState {
        &self.state
    }

    /// How many passes ran on the output.
    #[must_use]
    pub const fn renders(&self) -> u64 {
        self.renders
    }

    /// How many of them changed nothing.
    #[must_use]
    pub const fn skipped(&self) -> u64 {
        self.skipped
    }

    /// Milliseconds since the last pass, when there was one.
    #[must_use]
    pub const fn last_render_age_ms(&self) -> Option<u64> {
        self.last_render_age_ms
    }

    /// Milliseconds since the last pass that changed the output, when there was one.
    #[must_use]
    pub const fn last_change_age_ms(&self) -> Option<u64> {
        self.last_change_age_ms
    }

    /// The stages that were sampled, by name (`script`, `layout.tree`, ...).
    #[must_use]
    pub const fn stages(&self) -> &BTreeMap<String, StageStats> {
        &self.stages
    }
}

/// The counters of one `<bar>/<module>` entry, over every output and every copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleEntry {
    module: String,
    state: ModuleState,
    since_ms: u64,
    refreshes: BTreeMap<String, u64>,
    script_errors: BTreeMap<String, u64>,
    monitors: BTreeMap<String, MonitorRow>,
}

impl ModuleEntry {
    /// The entry called `module` (`<bar>/<module>`) in `state`, with no counters.
    #[must_use]
    pub fn new(module: impl Into<String>, state: ModuleState) -> Self {
        Self {
            module: module.into(),
            state,
            since_ms: 0,
            refreshes: BTreeMap::new(),
            script_errors: BTreeMap::new(),
            monitors: BTreeMap::new(),
        }
    }

    /// The same entry, `since_ms` milliseconds old.
    #[must_use]
    pub const fn with_since_ms(mut self, since_ms: u64) -> Self {
        self.since_ms = since_ms;
        self
    }

    /// The same entry, refreshed `count` times by the signal called `signal`.
    #[must_use]
    pub fn with_refresh(mut self, signal: impl Into<String>, count: u64) -> Self {
        self.refreshes.insert(signal.into(), count);
        self
    }

    /// The same entry, whose script failed `count` times in the call called `kind` (`init`,
    /// `refresh`, `render` or `callback`).
    #[must_use]
    pub fn with_script_error(mut self, kind: impl Into<String>, count: u64) -> Self {
        self.script_errors.insert(kind.into(), count);
        self
    }

    /// The same entry, with the counters of the output called `output`.
    #[must_use]
    pub fn with_monitor(mut self, output: impl Into<String>, row: MonitorRow) -> Self {
        self.monitors.insert(output.into(), row);
        self
    }

    /// The entry's name, `<bar>/<module>`.
    #[must_use]
    pub fn module(&self) -> &str {
        &self.module
    }

    /// Whether the module runs.
    #[must_use]
    pub const fn state(&self) -> &ModuleState {
        &self.state
    }

    /// Milliseconds since the entry was made, when the bar answered.
    #[must_use]
    pub const fn since_ms(&self) -> u64 {
        self.since_ms
    }

    /// How many refreshes each signal caused, by signal name.
    #[must_use]
    pub const fn refreshes(&self) -> &BTreeMap<String, u64> {
        &self.refreshes
    }

    /// How many times the script failed, by the call that failed (`init`, `refresh`, `render` or
    /// `callback`); a call that never failed has no key.
    #[must_use]
    pub const fn script_errors(&self) -> &BTreeMap<String, u64> {
        &self.script_errors
    }

    /// How many times the script failed, in every call.
    #[must_use]
    pub fn script_error_total(&self) -> u64 {
        let counts = self.script_errors.values();
        counts.fold(0, |sum, count| sum.saturating_add(*count))
    }

    /// The row of every output the module ran a pass on, by output name.
    #[must_use]
    pub const fn monitors(&self) -> &BTreeMap<String, MonitorRow> {
        &self.monitors
    }

    /// The passes over every output.
    #[must_use]
    pub fn renders(&self) -> u64 {
        self.sum(MonitorRow::renders)
    }

    /// The passes that changed nothing, over every output.
    #[must_use]
    pub fn skipped(&self) -> u64 {
        self.sum(MonitorRow::skipped)
    }

    /// The microseconds spent in the stage called `stage`, over every output.
    #[must_use]
    pub fn stage_total_us(&self, stage: &str) -> u64 {
        self.sum(|row| row.stages.get(stage).map_or(0, StageStats::total_us))
    }

    /// The microseconds spent in the four parent stages, over every output: what the entries are
    /// sorted by. A dotted child stage is inside its parent, so it is not counted twice.
    #[must_use]
    pub fn total_us(&self) -> u64 {
        self.sum(|row| {
            let parents = row.stages.iter().filter(|(name, _)| !name.contains('.'));
            parents.fold(0, |sum, (_, stage)| sum.saturating_add(stage.total_us()))
        })
    }

    /// The age of the most recent pass on any output, when there was one.
    #[must_use]
    pub fn last_render_age_ms(&self) -> Option<u64> {
        self.monitors
            .values()
            .filter_map(MonitorRow::last_render_age_ms)
            .min()
    }

    fn sum(&self, read: impl Fn(&MonitorRow) -> u64) -> u64 {
        let rows = self.monitors.values();
        rows.fold(0, |sum, row| sum.saturating_add(read(row)))
    }
}

/// The counters of every module the bar answered with, in the order it sorted them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatsAnswer {
    modules: Vec<ModuleEntry>,
}

impl StatsAnswer {
    /// An answer listing `modules`, which are already in order.
    #[must_use]
    pub const fn new(modules: Vec<ModuleEntry>) -> Self {
        Self { modules }
    }

    /// The entries, running modules first, then by time spent, largest first.
    #[must_use]
    pub fn modules(&self) -> &[ModuleEntry] {
        &self.modules
    }
}

#[cfg(test)]
mod tests;
