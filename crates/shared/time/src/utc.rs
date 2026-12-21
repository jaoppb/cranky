//! The UTC calendar date of a Unix timestamp, the date `tracing-appender` puts in the name of the
//! log files and the recorder of module costs puts in the name of its own.
use std::fmt;

use crate::civil::{self, SECONDS_PER_DAY};

/// A calendar date in UTC, ordered by year, then month, then day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UtcDate {
    year: i64,
    month: i64,
    day: i64,
}

impl UtcDate {
    /// The UTC date of the second `unix_secs` counts from 1970-01-01T00:00:00Z. A time before
    /// the epoch gives the date before 1970-01-01, and the date saturates far from the years 1
    /// to 9999.
    #[must_use]
    pub const fn from_unix_secs(unix_secs: i64) -> Self {
        let date = civil::date_from_days(unix_secs.div_euclid(SECONDS_PER_DAY));
        Self {
            year: date.year,
            month: date.month,
            day: date.day,
        }
    }

    /// The year, `2026` for 2026-12-20.
    #[must_use]
    pub const fn year(&self) -> i64 {
        self.year
    }

    /// The month from 1 to 12.
    #[must_use]
    pub const fn month(&self) -> i64 {
        self.month
    }

    /// The day of the month from 1 to 31.
    #[must_use]
    pub const fn day(&self) -> i64 {
        self.day
    }
}

impl fmt::Display for UtcDate {
    /// `YYYY-MM-DD`, each part zero padded.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{:04}-{:02}-{:02}",
            self.year, self.month, self.day
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_the_first_of_january_1970() {
        assert_eq!(UtcDate::from_unix_secs(0).to_string(), "1970-01-01");
    }

    #[test]
    fn the_last_second_of_a_day_is_still_that_day() {
        assert_eq!(UtcDate::from_unix_secs(86_399).to_string(), "1970-01-01");
        assert_eq!(UtcDate::from_unix_secs(86_400).to_string(), "1970-01-02");
    }

    #[test]
    fn a_time_before_the_epoch_is_the_day_before() {
        assert_eq!(UtcDate::from_unix_secs(-1).to_string(), "1969-12-31");
        assert_eq!(UtcDate::from_unix_secs(-86_400).to_string(), "1969-12-31");
        assert_eq!(UtcDate::from_unix_secs(-86_401).to_string(), "1969-12-30");
    }

    #[test]
    fn a_leap_day_and_a_year_end_are_dated() {
        // 2024-02-29T12:00:00Z and 2026-12-31T23:59:59Z.
        assert_eq!(
            UtcDate::from_unix_secs(1_709_208_000).to_string(),
            "2024-02-29"
        );
        assert_eq!(
            UtcDate::from_unix_secs(1_798_761_599).to_string(),
            "2026-12-31"
        );
        assert_eq!(
            UtcDate::from_unix_secs(1_798_761_600).to_string(),
            "2027-01-01"
        );
    }

    #[test]
    fn the_parts_are_readable_and_ordered() {
        let date = UtcDate::from_unix_secs(1_798_761_599);
        assert_eq!((date.year(), date.month(), date.day()), (2026, 12, 31));
        assert!(UtcDate::from_unix_secs(0) < UtcDate::from_unix_secs(86_400));
    }
}
