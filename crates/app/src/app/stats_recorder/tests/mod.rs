//! The recorder's core and file side, driven with times passed in and a directory of their own.
//! The task is proved by the integration case that stops a real bar.
mod breaker;
mod files;
mod reload;
mod retention;
mod sums;
mod task;

use super::job::Job;
use super::moment::Moment;
use super::recorder::{Notice, Recorder};
use cranky_config::domain::StatsConfig;
use cranky_events::signals::SignalKind;
use cranky_module_runtime::domain::stats::{
    ModuleStats, PassEnd, PassTimings, Segment, StatsKey, StatsTable,
};
use cranky_module_runtime::test_support::{record_pass, record_refresh};
use cranky_primitives::{BarName, ModuleKey, MonitorId};
use cranky_test_utils::TestHome;
use cranky_time::UtcDate;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 2026-12-20T12:00:00Z, the wall clock of the first moment of every test.
const NOON: i64 = 1_797_768_000;

const ENABLED: &str = "record = true\ninterval_secs = 60";
const ENABLED_30: &str = "record = true\ninterval_secs = 30";
const DISABLED: &str = "record = false\ninterval_secs = 60";

fn config(text: &str) -> StatsConfig {
    toml::from_str(text).unwrap()
}

/// A recorder over a table of its own, a directory of its own and a clock that only moves when a
/// test says so.
struct Fixture {
    table: Arc<StatsTable>,
    recorder: Recorder,
    directory: PathBuf,
    mono: Instant,
    _home: TestHome,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let home = TestHome::new(label);
        let directory = home.path().join("state");
        std::fs::create_dir_all(&directory).unwrap();
        let table = Arc::new(StatsTable::default());
        Self {
            recorder: Recorder::new(Arc::clone(&table)),
            table,
            directory,
            mono: Instant::now(),
            _home: home,
        }
    }

    /// The moment `seconds` after the first one, by both clocks.
    fn after(&self, seconds: u64) -> Moment {
        let wall = NOON.saturating_add(i64::try_from(seconds).unwrap());
        Moment::new(
            wall,
            self.mono.checked_add(Duration::from_secs(seconds)).unwrap(),
        )
    }

    /// The moment `milliseconds` after the first one, by both clocks.
    fn after_millis(&self, milliseconds: u64) -> Moment {
        let wall = NOON.saturating_add(i64::try_from(milliseconds / 1000).unwrap());
        let mono = self
            .mono
            .checked_add(Duration::from_millis(milliseconds))
            .unwrap();
        Moment::new(wall, mono)
    }

    fn entry(&self, bar: &str, module: &str) -> Arc<ModuleStats> {
        let key = ModuleKey::from_name(BarName::new(bar).unwrap(), module);
        self.table.entry(&StatsKey::from(&key))
    }

    /// A pass of `module` of the bar `top` on an output whose script took some milliseconds, as
    /// `(output, milliseconds)`.
    fn pass(&self, module: &str, took: (&str, u64)) {
        let (output, millis) = took;
        let timings = PassTimings::default()
            .with(Segment::Script, Duration::from_millis(millis))
            .with(Segment::Layout, Duration::from_millis(1));
        record_pass(
            &self.entry("top", module),
            &MonitorId::new(output),
            (&timings, PassEnd::Rendered),
        );
    }

    /// A pass of `module` of the bar `top` on `output` that the differ stopped.
    fn skipped(&self, module: &str, output: &str) {
        let timings = PassTimings::default().with(Segment::Script, Duration::from_millis(1));
        record_pass(
            &self.entry("top", module),
            &MonitorId::new(output),
            (&timings, PassEnd::Skipped),
        );
    }

    fn refresh(&self, module: &str, signal: SignalKind) {
        record_refresh(&self.entry("top", module), &[signal]);
    }

    /// Runs `job` in the directory and tells the recorder how it went, as the task does at
    /// `now`; the notices come back.
    fn run(&mut self, job: Option<Job>, now: Moment) -> Vec<Notice> {
        let Some(job) = job else {
            return Vec::new();
        };
        let report = job.run(&self.directory);
        self.recorder.settled(report, now)
    }

    /// Configures the recorder at `now` and runs what that asks for.
    fn configure(&mut self, text: &str, now: Moment) -> Vec<Notice> {
        let job = self.recorder.configure(config(text), now);
        self.run(job, now)
    }

    /// Ticks the recorder at `now` and runs what that asks for.
    fn tick(&mut self, now: Moment) -> Vec<Notice> {
        let job = self.recorder.tick(now);
        self.run(job, now)
    }

    /// The path of the stats file of the day `unix_secs` falls on.
    fn day_file(&self, unix_secs: i64) -> PathBuf {
        let date = UtcDate::from_unix_secs(unix_secs);
        self.directory.join(format!("stats-{date}.jsonl"))
    }

    /// Every line of the file of the day of the first moment, parsed; none when there is no
    /// file.
    fn lines(&self) -> Vec<Value> {
        let text = std::fs::read_to_string(self.day_file(NOON)).unwrap_or_default();
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// The names in the directory, sorted.
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

/// The module `name`'s lines of `lines`.
fn of_module<'a>(lines: &'a [Value], name: &str) -> Vec<&'a Value> {
    lines.iter().filter(|line| line["module"] == name).collect()
}
