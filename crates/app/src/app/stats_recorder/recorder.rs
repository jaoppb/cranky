//! The core of the recorder: when to read the table, what to write and what a failure means.
//!
//! Pure state, with the times passed in: it reads the stats table and returns the [`Job`]s to
//! run, and it is told how each one went. The task runs the jobs and keeps the timers.
use super::breaker::Breaker;
use super::collector::Collector;
use super::job::{Job, Report, Role};
use super::moment::Moment;
use cranky_config::domain::{Recording, StatsConfig};
use cranky_module_runtime::domain::stats::StatsTable;
use cranky_time::UtcDate;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something the bar should tell the person, after a job.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Notice {
    /// A line could not be written; when `retry_in` is set recording is paused for that long.
    WriteFailed {
        error: String,
        retry_in: Option<Duration>,
    },
    /// Writing works again after a pause.
    Recovered,
    /// Old files could not all be deleted.
    PruneFailed(String),
}

/// A recording in progress.
#[derive(Debug)]
struct Running {
    config: StatsConfig,
    breaker: Breaker,
    /// The baseline; none while the breaker is open, which drops it.
    collector: Option<Collector>,
    /// The UTC day of the last tick, to notice a day change.
    day: UtcDate,
}

impl Running {
    /// Ends the pause of an open breaker that is over at `now`, with a new baseline.
    fn try_resume(&mut self, table: &StatsTable, now: Moment) {
        if self.breaker.resume(now.mono()) {
            self.collector = Some(Collector::start(table, now));
        }
    }

    const fn interval(&self) -> Duration {
        Duration::from_secs(self.config.interval_secs().secs())
    }
}

/// Decides what to record, from the stats table and the `[stats]` configuration.
#[derive(Debug)]
pub(super) struct Recorder {
    table: Arc<StatsTable>,
    running: Option<Running>,
}

impl Recorder {
    /// A recorder that records nothing until it is configured.
    pub(super) const fn new(table: Arc<StatsTable>) -> Self {
        Self {
            table,
            running: None,
        }
    }

    /// When the next tick is due: the end of the interval, or of the pause when the breaker is
    /// open; `None` when nothing is recorded.
    pub(super) fn wake_at(&self) -> Option<Instant> {
        let running = self.running.as_ref()?;
        running.breaker.retry_at().or_else(|| {
            let collector = running.collector.as_ref()?;
            Some(collector.since().mono_after(running.interval()))
        })
    }

    /// Takes the `[stats]` table of a configuration that was just published at `now`; see the
    /// reload rules of the issue: a start takes a baseline, a stop writes the partial interval,
    /// a new interval restarts the timer, an unchanged table does nothing, and anything but a
    /// closed breaker starts over.
    pub(super) fn configure(&mut self, config: StatsConfig, now: Moment) -> Option<Job> {
        match (self.running.take(), config.record()) {
            (None, Recording::Disabled) => None,
            (None, Recording::Enabled) => self.start(config, now),
            (Some(running), Recording::Disabled) => self.stop(running, now),
            (Some(running), Recording::Enabled) => self.reconfigure(running, (config, now)),
        }
    }

    /// Does what is due at `now`, when the timer fires: ends a pause, or reads the table, and
    /// on a new UTC day deletes the old files too.
    pub(super) fn tick(&mut self, now: Moment) -> Option<Job> {
        let running = self.running.as_mut()?;
        if running.breaker.is_open() {
            running.try_resume(&self.table, now);
            return None;
        }
        let lines = running.collector.as_mut()?.collect(&self.table, now);
        let today = UtcDate::from_unix_secs(now.wall());
        let new_day = today != running.day;
        running.day = today;
        Job::new(new_day.then_some(today), lines, Role::Tick)
    }

    /// Stops recording for good, at the shutdown point: the partial interval, unless the
    /// breaker is open.
    pub(super) fn finish(&mut self, now: Moment) -> Option<Job> {
        let running = self.running.take()?;
        self.stop(running, now)
    }

    /// Takes the report of a job that ran, and returns what to tell the person.
    pub(super) fn settled(&mut self, report: Report, now: Moment) -> Vec<Notice> {
        let mut notices: Vec<Notice> = report
            .retention
            .map(Notice::PruneFailed)
            .into_iter()
            .collect();
        match (report.role, report.failure) {
            (Role::Tick, Some(error)) => notices.extend(self.tripped(error, now)),
            (Role::Tick, None) if report.written > 0 => notices.extend(self.recovered()),
            (Role::FinalLoud, Some(error)) => notices.push(Notice::WriteFailed {
                error,
                retry_in: None,
            }),
            (Role::Tick | Role::FinalLoud | Role::FinalQuiet, _) => {}
        }
        notices
    }

    fn start(&mut self, config: StatsConfig, now: Moment) -> Option<Job> {
        let day = UtcDate::from_unix_secs(now.wall());
        self.running = Some(Running {
            config,
            breaker: Breaker::Closed,
            collector: Some(Collector::start(&self.table, now)),
            day,
        });
        Job::new(Some(day), Vec::new(), Role::Tick)
    }

    fn stop(&self, running: Running, now: Moment) -> Option<Job> {
        let role = if running.breaker.is_closed() {
            Role::FinalLoud
        } else {
            Role::FinalQuiet
        };
        let mut collector = running.collector?;
        let lines = collector.collect(&self.table, now);
        Job::new(None, lines, role)
    }

    fn reconfigure(&mut self, mut running: Running, change: (StatsConfig, Moment)) -> Option<Job> {
        let (config, now) = change;
        if !running.breaker.is_closed() {
            return self.start(config, now);
        }
        if running.config == config {
            self.running = Some(running);
            return None;
        }
        running.config = config;
        let lines = running
            .collector
            .as_mut()
            .map_or_default(|collector| collector.collect(&self.table, now));
        self.running = Some(running);
        Job::new(None, lines, Role::Tick)
    }

    /// Opens the breaker after a failed tick; only the failure that opens a closed one is told.
    fn tripped(&mut self, error: String, now: Moment) -> Option<Notice> {
        let running = self.running.as_mut()?;
        running.collector = None;
        let first = running.interval();
        let retry_in = running.breaker.fail(now.mono(), first)?;
        Some(Notice::WriteFailed {
            error,
            retry_in: Some(retry_in),
        })
    }

    fn recovered(&mut self) -> Option<Notice> {
        let running = self.running.as_mut()?;
        running.breaker.succeed().then_some(Notice::Recovered)
    }
}
