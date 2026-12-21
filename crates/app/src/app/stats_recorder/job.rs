//! The work of one tick on the disk, built by the core and run on a blocking worker.
use super::files::{self, FileError};
use super::line::Line;
use super::retention;
use cranky_time::UtcDate;
use std::path::Path;

/// What a job is for, which decides what its failure means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// A tick or the start of a recording: a failure opens the circuit breaker.
    Tick,
    /// The last write of a recording that stops while the breaker is closed: a failure is
    /// warned about and nothing else follows.
    FinalLoud,
    /// The last write of a recording that stops while the breaker is on trial: a failure is not
    /// reported.
    FinalQuiet,
}

/// The lines to append and the retention to run, in the order a tick does them.
#[derive(Debug)]
pub(super) struct Job {
    retention: Option<UtcDate>,
    lines: Vec<Line>,
    role: Role,
}

/// What a job did.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Report {
    pub(super) role: Role,
    /// Why the lines could not be written, when they could not.
    pub(super) failure: Option<String>,
    /// Why retention could not finish, when it could not.
    pub(super) retention: Option<String>,
    /// How many lines were written.
    pub(super) written: usize,
}

impl Report {
    /// The report of a job of `role` whose worker did not come back, for `reason`.
    pub(super) const fn failed_to_run(role: Role, reason: String) -> Self {
        Self {
            role,
            failure: Some(reason),
            retention: None,
            written: 0,
        }
    }
}

impl Job {
    /// A job that deletes the old files as of `retention` when it is set, then appends `lines`;
    /// `None` when there is nothing to do.
    pub(super) fn new(retention: Option<UtcDate>, lines: Vec<Line>, role: Role) -> Option<Self> {
        (retention.is_some() || !lines.is_empty()).then_some(Self {
            retention,
            lines,
            role,
        })
    }

    /// What this job is for.
    pub(super) const fn role(&self) -> Role {
        self.role
    }

    /// The report of a job that could not even start, because `reason` went wrong.
    pub(super) const fn failed(&self, reason: String) -> Report {
        Report::failed_to_run(self.role, reason)
    }

    /// Runs retention, then appends the lines to the file of the day of their `start`, in
    /// `directory`.
    pub(super) fn run(&self, directory: &Path) -> Report {
        let retention = self
            .retention
            .and_then(|today| retention::prune(directory, today).err());
        let outcome = self.append(directory);
        Report {
            role: self.role,
            written: if outcome.is_ok() { self.lines.len() } else { 0 },
            failure: outcome.err().map(|error| error.to_string()),
            retention,
        }
    }

    fn append(&self, directory: &Path) -> Result<(), FileError> {
        let Some(first) = self.lines.first() else {
            return Ok(());
        };
        let texts = self
            .lines
            .iter()
            .map(Line::to_text)
            .collect::<Result<Vec<_>, _>>()?;
        files::append(directory, UtcDate::from_unix_secs(first.start), &texts)
    }
}
