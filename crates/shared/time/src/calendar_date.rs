//! A day of the proleptic Gregorian calendar and the arithmetic on it.

use crate::LocalTime;
use crate::civil;

/// The first and last year a [`CalendarDate`] holds, so that a year always has four digits.
pub const YEARS: std::ops::RangeInclusive<i64> = 1..=9999;

/// A valid day of a year in [`YEARS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarDate {
    year: i64,
    month: i64,
    day: i64,
}

/// A distance between two dates, as whole years, months, weeks and days, any of them negative.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateDuration {
    years: i64,
    months: i64,
    weeks: i64,
    days: i64,
}

impl DateDuration {
    /// The distance of `(years, months)` and `(weeks, days)`.
    #[must_use]
    pub const fn new((years, months): (i64, i64), (weeks, days): (i64, i64)) -> Self {
        Self {
            years,
            months,
            weeks,
            days,
        }
    }
}

impl CalendarDate {
    /// The date `year`-`month`-`day`, or `None` when there is no such day in [`YEARS`].
    #[must_use]
    pub fn new(year: i64, month: i64, day: i64) -> Option<Self> {
        let exists = YEARS.contains(&year)
            && (1..=12).contains(&month)
            && (1..=Self::month_length(year, month)).contains(&day);
        exists.then_some(Self { year, month, day })
    }

    /// The number of days of `month` (1 to 12) in `year`.
    #[must_use]
    pub const fn month_length(year: i64, month: i64) -> i64 {
        civil::days_in_month(year, month)
    }

    /// The date `local` shows.
    #[must_use]
    pub const fn shown_by(local: &LocalTime) -> Self {
        Self {
            year: local.year(),
            month: local.month(),
            day: local.day(),
        }
    }

    /// The local date of the instant `unix_seconds` in the zone of `zone`, or `None` when it falls
    /// outside [`YEARS`] there, where [`LocalTime::at_second`] would clamp it.
    #[must_use]
    pub fn at_second(zone: &LocalTime, unix_seconds: i64) -> Option<Self> {
        let time = zone.at_second(unix_seconds);
        let local = unix_seconds.checked_add(time.offset_seconds())?;
        Self::from_day_number(local.div_euclid(civil::SECONDS_PER_DAY))?;
        Some(Self::shown_by(&time))
    }

    /// The year, in [`YEARS`].
    #[must_use]
    pub const fn year(self) -> i64 {
        self.year
    }

    /// 1 to 12.
    #[must_use]
    pub const fn month(self) -> i64 {
        self.month
    }

    /// 1 to the length of the month.
    #[must_use]
    pub const fn day(self) -> i64 {
        self.day
    }

    /// The ISO 8601 day of the week: 1 is Monday, 7 is Sunday.
    #[must_use]
    pub const fn day_of_week(self) -> i64 {
        // `civil::weekday` counts from Sunday as 0.
        match civil::weekday(self.day_number()) {
            0 => 7,
            weekday => weekday,
        }
    }

    /// 1 for January 1.
    #[must_use]
    pub const fn day_of_year(self) -> i64 {
        self.day_number()
            .saturating_sub(civil::days_from_date(self.year, 1, 1))
            .saturating_add(1)
    }

    /// The number of days of this date's month.
    #[must_use]
    pub const fn days_in_month(self) -> i64 {
        Self::month_length(self.year, self.month)
    }

    /// 365, or 366 in a leap year.
    #[must_use]
    pub const fn days_in_year(self) -> i64 {
        if civil::is_leap_year(self.year) {
            366
        } else {
            365
        }
    }

    /// Whether this date's year has a February 29.
    #[must_use]
    pub const fn in_leap_year(self) -> bool {
        civil::is_leap_year(self.year)
    }

    /// The ISO 8601 week as `(year_of_week, week_of_year)`: weeks start on Monday and belong to
    /// the year of their Thursday.
    #[must_use]
    pub const fn week(self) -> (i64, i64) {
        let thursday = self
            .day_number()
            .saturating_add(4_i64.saturating_sub(self.day_of_week()));
        let year = civil::date_from_days(thursday).year;
        let elapsed = thursday.saturating_sub(civil::days_from_date(year, 1, 1));
        (year, elapsed.div_euclid(7).saturating_add(1))
    }

    /// This date moved by `duration`: first by its years and months, keeping the day within the
    /// month reached, then by its weeks and days. `None` when a step leaves [`YEARS`].
    #[must_use]
    pub fn checked_add(self, duration: DateDuration) -> Option<Self> {
        let moved = self.checked_add_months(duration.years, duration.months)?;
        let days = duration.weeks.checked_mul(7)?.checked_add(duration.days)?;
        Self::from_day_number(moved.day_number().checked_add(days)?)
    }

    /// The days from this date to `later`, negative when `later` is before it.
    #[must_use]
    pub const fn days_until(self, later: Self) -> i64 {
        later.day_number().saturating_sub(self.day_number())
    }

    fn checked_add_months(self, years: i64, months: i64) -> Option<Self> {
        let total = years
            .checked_add(self.year)?
            .checked_mul(12)?
            .checked_add(self.month.saturating_sub(1))?
            .checked_add(months)?;
        let year = total.div_euclid(12);
        let month = total.rem_euclid(12).saturating_add(1);
        Self::new(year, month, self.day.min(Self::month_length(year, month)))
    }

    /// The days from 1970-01-01.
    const fn day_number(self) -> i64 {
        civil::days_from_date(self.year, self.month, self.day)
    }

    /// The date `days` days from 1970-01-01.
    fn from_day_number(days: i64) -> Option<Self> {
        let first = civil::days_from_date(*YEARS.start(), 1, 1);
        let last = civil::days_from_date(*YEARS.end(), 12, 31);
        if !(first..=last).contains(&days) {
            return None;
        }
        let date = civil::date_from_days(days);
        Self::new(date.year, date.month, date.day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;
    use crate::test_support::{instant, located};

    fn date(year: i64, month: i64, day: i64) -> CalendarDate {
        CalendarDate::new(year, month, day).unwrap()
    }

    fn moved(from: CalendarDate, months: (i64, i64), days: (i64, i64)) -> Option<CalendarDate> {
        from.checked_add(DateDuration::new(months, days))
    }

    #[test]
    fn test_only_days_that_exist_in_the_years_are_dates() {
        assert!(CalendarDate::new(2028, 2, 29).is_some());
        for (year, month, day) in [
            (2027, 2, 29),
            (2027, 4, 31),
            (2027, 13, 1),
            (2027, 0, 1),
            (2027, 1, 0),
            (0, 12, 31),
            (10_000, 1, 1),
        ] {
            assert_eq!(
                CalendarDate::new(year, month, day),
                None,
                "{year}-{month}-{day}"
            );
        }
    }

    #[test]
    fn test_the_fields_of_a_date() {
        // A Sunday, the last day of a leap year.
        let last = date(2028, 12, 31);
        assert_eq!(last.day_of_week(), 7);
        assert_eq!(last.day_of_year(), 366);
        assert_eq!(last.days_in_year(), 366);
        assert_eq!(last.days_in_month(), 31);
        assert!(last.in_leap_year());
    }

    #[test]
    fn test_the_fields_of_a_date_in_a_common_year() {
        let first = date(2027, 2, 1);
        assert_eq!(first.day_of_week(), 1);
        assert_eq!(first.day_of_year(), 32);
        assert_eq!(first.days_in_year(), 365);
        assert!(!first.in_leap_year());
    }

    #[test]
    fn test_a_week_belongs_to_the_year_of_its_thursday() {
        assert_eq!(date(2027, 1, 3).week(), (2026, 53));
        assert_eq!(date(2027, 1, 4).week(), (2027, 1));
        assert_eq!(date(2024, 12, 30).week(), (2025, 1));
        assert_eq!(date(1, 1, 1).week(), (1, 1));
        assert_eq!(date(9999, 12, 31).week(), (9999, 52));
    }

    #[test]
    fn test_months_are_added_before_days_and_keep_the_day_within_the_month() {
        let end = date(2027, 1, 31);
        assert_eq!(moved(end, (0, 1), (0, 0)), Some(date(2027, 2, 28)));
        assert_eq!(moved(end, (0, 1), (0, 1)), Some(date(2027, 3, 1)));
        assert_eq!(moved(end, (1, 1), (0, 0)), Some(date(2028, 2, 29)));
        assert_eq!(moved(end, (0, -2), (1, 1)), Some(date(2026, 12, 8)));
        assert_eq!(
            moved(date(2028, 2, 29), (1, 0), (0, 0)),
            Some(date(2029, 2, 28))
        );
    }

    #[test]
    fn test_a_step_out_of_the_years_is_no_date() {
        let last = date(9999, 12, 31);
        assert_eq!(moved(last, (0, 0), (0, 1)), None);
        assert_eq!(moved(last, (0, 1), (0, -40)), None);
        assert_eq!(moved(date(1, 1, 1), (0, 0), (0, -1)), None);
    }

    #[test]
    fn test_a_huge_step_is_no_date_and_does_not_overflow() {
        let last = date(9999, 12, 31);
        for huge in [i64::MAX, i64::MIN] {
            assert_eq!(moved(last, (huge, 0), (0, 0)), None);
            assert_eq!(moved(last, (0, huge), (0, 0)), None);
            assert_eq!(moved(last, (0, 0), (huge, 0)), None);
            assert_eq!(moved(last, (0, 0), (0, huge)), None);
        }
    }

    #[test]
    fn test_days_until_counts_across_years_and_backwards() {
        assert_eq!(date(2026, 12, 31).days_until(date(2027, 1, 2)), 2);
        assert_eq!(date(2028, 3, 1).days_until(date(2028, 2, 28)), -2);
    }

    #[test]
    fn test_an_instant_outside_the_years_has_no_date() {
        let zone = LocalTime::utc(0);
        assert_eq!(
            CalendarDate::at_second(&zone, 86_400),
            Some(date(1970, 1, 2))
        );
        assert_eq!(CalendarDate::at_second(&zone, -1), Some(date(1969, 12, 31)));
        assert_eq!(CalendarDate::at_second(&zone, 253_402_300_800), None);
        assert_eq!(CalendarDate::at_second(&zone, -62_135_596_801), None);
        assert_eq!(CalendarDate::at_second(&zone, i64::MAX), None);
    }

    #[test]
    fn test_an_instant_has_the_date_of_the_zone() {
        let zone = LocalTime::at_instant(instant(0), &located("America/Sao_Paulo"), Source::Utc);
        // 2027-01-01T01:00:00Z is still the last day of 2026 three hours west.
        assert_eq!(
            CalendarDate::at_second(&zone, 1_798_765_200),
            Some(date(2026, 12, 31))
        );
        // The first instant of year 10000 in UTC is still year 9999 there.
        assert_eq!(
            CalendarDate::at_second(&zone, 253_402_300_800),
            Some(date(9999, 12, 31))
        );
    }
}
