//! The `[stats]` table of `config.toml`: whether the bar records its module costs to a daily file,
//! and how often.
use std::fmt;

use serde::{Deserialize, Serialize};

/// The lowest `interval_secs` the recorder accepts.
const MIN_INTERVAL_SECS: u64 = 10;
/// The highest `interval_secs` the recorder accepts.
const MAX_INTERVAL_SECS: u64 = 3600;
/// The `interval_secs` used when the table does not set one.
const DEFAULT_INTERVAL_SECS: u64 = 60;

/// Whether the cost snapshots are written to a file.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(from = "bool", into = "bool")]
pub enum Recording {
    /// Nothing is written: no file is created and none is deleted.
    #[default]
    Disabled,
    /// A snapshot is appended to the day's file on every interval.
    Enabled,
}

impl From<bool> for Recording {
    fn from(record: bool) -> Self {
        if record {
            Self::Enabled
        } else {
            Self::Disabled
        }
    }
}

impl From<Recording> for bool {
    fn from(recording: Recording) -> Self {
        recording == Recording::Enabled
    }
}

/// How many seconds one recorded interval lasts, from 10 to 3600.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "u64", into = "u64")]
pub struct RecordingInterval(u64);

impl RecordingInterval {
    /// The interval in seconds.
    #[must_use]
    pub const fn secs(self) -> u64 {
        self.0
    }
}

impl Default for RecordingInterval {
    fn default() -> Self {
        Self(DEFAULT_INTERVAL_SECS)
    }
}

impl From<RecordingInterval> for u64 {
    fn from(interval: RecordingInterval) -> Self {
        interval.0
    }
}

/// The `interval_secs` of `[stats]` is outside its bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntervalOutOfRange(u64);

impl fmt::Display for IntervalOutOfRange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "stats.interval_secs is {}, it must be from {MIN_INTERVAL_SECS} to {MAX_INTERVAL_SECS}",
            self.0
        )
    }
}

impl std::error::Error for IntervalOutOfRange {}

impl TryFrom<u64> for RecordingInterval {
    type Error = IntervalOutOfRange;

    fn try_from(secs: u64) -> Result<Self, Self::Error> {
        if (MIN_INTERVAL_SECS..=MAX_INTERVAL_SECS).contains(&secs) {
            Ok(Self(secs))
        } else {
            Err(IntervalOutOfRange(secs))
        }
    }
}

/// The `[stats]` table: `record` turns the daily cost file on (off by default) and
/// `interval_secs` sets how often a snapshot is appended (60 by default, from 10 to 3600).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct StatsConfig {
    #[serde(default)]
    record: Recording,
    #[serde(default)]
    interval_secs: RecordingInterval,
}

impl StatsConfig {
    /// Whether snapshots are written.
    #[must_use]
    pub const fn record(&self) -> Recording {
        self.record
    }

    /// The length of one recorded interval.
    #[must_use]
    pub const fn interval_secs(&self) -> RecordingInterval {
        self.interval_secs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(content: &str) -> Result<StatsConfig, toml::de::Error> {
        toml::from_str(content)
    }

    #[test]
    fn an_empty_table_records_nothing_every_minute() {
        let stats = parse("").unwrap();
        assert_eq!(stats.record(), Recording::Disabled);
        assert_eq!(stats.interval_secs().secs(), 60);
        assert_eq!(stats, StatsConfig::default());
    }

    #[test]
    fn record_true_turns_recording_on() {
        assert_eq!(parse("record = true").unwrap().record(), Recording::Enabled);
        assert_eq!(
            parse("record = false").unwrap().record(),
            Recording::Disabled
        );
    }

    #[test]
    fn the_bounds_are_inclusive() {
        assert_eq!(
            parse("interval_secs = 10").unwrap().interval_secs().secs(),
            10
        );
        assert_eq!(
            parse("interval_secs = 3600")
                .unwrap()
                .interval_secs()
                .secs(),
            3600
        );
    }

    #[test]
    fn an_interval_out_of_bounds_names_the_key_and_the_bounds() {
        for secs in [0, 9, 3601] {
            let error = parse(&format!("interval_secs = {secs}"))
                .unwrap_err()
                .to_string();
            assert!(error.contains("stats.interval_secs"), "{error}");
            assert!(error.contains("10 to 3600"), "{error}");
        }
    }

    #[test]
    fn a_negative_or_fractional_interval_is_an_error() {
        assert!(parse("interval_secs = -5").is_err());
        assert!(parse("interval_secs = 10.5").is_err());
    }
}
