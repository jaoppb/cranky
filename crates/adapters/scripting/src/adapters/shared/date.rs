//! The rules of `sys.time.today`, `date`, `add` and `days_between`, which both engines share.
use crate::adapters::shared::format::FormatValue;
use crate::adapters::shared::script_time::ScriptTime;
use cranky_primitives::numeric::f64_to_i64;
use cranky_time::{CalendarDate, DateDuration, YEARS};
use std::collections::BTreeMap;

/// The keys a duration may hold.
const DURATION_KEYS: [&str; 4] = ["years", "months", "weeks", "days"];

/// A script value as `sys.time` reads it, whichever engine it came from.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::adapters) enum DateArgument {
    /// A table or map, by its keys.
    Fields(BTreeMap<String, FormatValue>),
    /// Anything else.
    Value(FormatValue),
}

/// A field of the table or map a script receives for a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::adapters) enum DateField {
    /// A whole number.
    Number(i64),
    /// Yes or no.
    Flag(YearKind),
}

/// Whether a year has a February 29.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::adapters) enum YearKind {
    /// It has one.
    Leap,
    /// It has none.
    Common,
}

/// A `sys.time` call that has no answer; its text is the script error of both engines.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("sys.time.{function}: expected {expected}")]
pub(in crate::adapters) struct DateError {
    function: &'static str,
    expected: String,
}

/// The function and the argument a value is read for, to name them in an error.
type Slot = (&'static str, &'static str);

/// Today's date.
pub(in crate::adapters) fn today(time: &ScriptTime) -> CalendarDate {
    CalendarDate::shown_by(&time.latest())
}

/// The date `value` names: a table of year, month and day, or the local date of an instant in
/// Unix seconds, in the zone of the latest time.
pub(in crate::adapters) fn date(
    time: &ScriptTime,
    value: &DateArgument,
) -> Result<CalendarDate, DateError> {
    let slot = ("date", "value");
    match value {
        DateArgument::Fields(fields) => from_fields(fields, slot),
        DateArgument::Value(value) => from_instant(time, value, slot),
    }
}

/// `date` moved by `duration`.
pub(in crate::adapters) fn add(
    date: &DateArgument,
    duration: &DateArgument,
) -> Result<CalendarDate, DateError> {
    let date = date_of(date, ("add", "date"))?;
    let duration = duration_of(duration, ("add", "duration"))?;
    date.checked_add(duration)
        .ok_or_else(|| error("add", format!("the result to be {}", year_range())))
}

/// The days from the date `from` to the date `to`.
pub(in crate::adapters) fn days_between(
    from: &DateArgument,
    until: &DateArgument,
) -> Result<i64, DateError> {
    let start = date_of(from, ("days_between", "from"))?;
    let end = date_of(until, ("days_between", "to"))?;
    Ok(start.days_until(end))
}

/// The fields of `date` under the names a script reads them by.
pub(in crate::adapters) const fn fields(date: CalendarDate) -> [(&'static str, DateField); 10] {
    let (year_of_week, week_of_year) = date.week();
    let leap = if date.in_leap_year() {
        YearKind::Leap
    } else {
        YearKind::Common
    };
    [
        ("year", DateField::Number(date.year())),
        ("month", DateField::Number(date.month())),
        ("day", DateField::Number(date.day())),
        ("day_of_week", DateField::Number(date.day_of_week())),
        ("day_of_year", DateField::Number(date.day_of_year())),
        ("days_in_month", DateField::Number(date.days_in_month())),
        ("days_in_year", DateField::Number(date.days_in_year())),
        ("in_leap_year", DateField::Flag(leap)),
        ("week_of_year", DateField::Number(week_of_year)),
        ("year_of_week", DateField::Number(year_of_week)),
    ]
}

const fn error(function: &'static str, expected: String) -> DateError {
    DateError { function, expected }
}

fn year_range() -> String {
    format!("from year {} to year {}", YEARS.start(), YEARS.end())
}

/// `value` as a whole number: an integer, or a finite float with no fraction.
fn whole(value: Option<&FormatValue>) -> Option<i64> {
    match value? {
        FormatValue::Whole(whole) => Some(*whole),
        FormatValue::Fraction(fraction) if is_whole(*fraction) => Some(f64_to_i64(*fraction)),
        _ => None,
    }
}

const fn is_whole(fraction: f64) -> bool {
    fraction.is_finite() && fraction.trunc().to_bits() == fraction.to_bits()
}

fn from_instant(
    time: &ScriptTime,
    value: &FormatValue,
    (function, argument): Slot,
) -> Result<CalendarDate, DateError> {
    let unix = whole(Some(value)).ok_or_else(|| {
        let kinds = "a table of year, month and day or a whole number of Unix seconds";
        error(function, format!("{argument} to be {kinds}"))
    })?;
    CalendarDate::at_second(&time.latest(), unix).ok_or_else(|| {
        error(
            function,
            format!("{argument} to be an instant {}", year_range()),
        )
    })
}

fn date_of(value: &DateArgument, slot: Slot) -> Result<CalendarDate, DateError> {
    match value {
        DateArgument::Fields(fields) => from_fields(fields, slot),
        DateArgument::Value(_) => Err(error(
            slot.0,
            format!("{} to be a table of year, month and day", slot.1),
        )),
    }
}

/// The date of the `year`, `month` and `day` of `fields`; other keys are ignored.
fn from_fields(
    fields: &BTreeMap<String, FormatValue>,
    slot: Slot,
) -> Result<CalendarDate, DateError> {
    let year = field(fields, (slot, "year"), (*YEARS.start(), *YEARS.end()))?;
    let month = field(fields, (slot, "month"), (1, 12))?;
    let length = CalendarDate::month_length(year, month);
    let day = field(fields, (slot, "day"), (1, length))?;
    CalendarDate::new(year, month, day).ok_or_else(|| {
        let (function, argument) = slot;
        error(function, format!("{argument} to be a date"))
    })
}

/// The whole number `fields` holds under `name`, which must be from `first` to `last`.
fn field(
    fields: &BTreeMap<String, FormatValue>,
    ((function, argument), name): (Slot, &str),
    (first, last): (i64, i64),
) -> Result<i64, DateError> {
    let number = whole(fields.get(name))
        .ok_or_else(|| error(function, format!("{argument}.{name} to be a whole number")))?;
    if (first..=last).contains(&number) {
        return Ok(number);
    }
    let range = format!("{argument}.{name} to be from {first} to {last}");
    Err(error(function, range))
}

fn duration_of(value: &DateArgument, slot: Slot) -> Result<DateDuration, DateError> {
    let (function, argument) = slot;
    let fields = match value {
        DateArgument::Fields(fields)
            if fields
                .keys()
                .all(|key| DURATION_KEYS.contains(&key.as_str())) =>
        {
            fields
        }
        _ => {
            let keys = "a table of years, months, weeks and days and no other key";
            return Err(error(function, format!("{argument} to be {keys}")));
        }
    };
    let part = |name| part_of(fields, (slot, name));
    Ok(DateDuration::new(
        (part("years")?, part("months")?),
        (part("weeks")?, part("days")?),
    ))
}

/// The whole number a duration holds under `name`, which is 0 when it has none.
fn part_of(
    fields: &BTreeMap<String, FormatValue>,
    ((function, argument), name): (Slot, &str),
) -> Result<i64, DateError> {
    if !fields.contains_key(name) {
        return Ok(0);
    }
    whole(fields.get(name))
        .ok_or_else(|| error(function, format!("{argument}.{name} to be a whole number")))
}

#[cfg(test)]
mod tests {
    use super::FormatValue::{Absent, Fraction, Text, Whole};
    use super::*;

    fn table(entries: &[(&str, FormatValue)]) -> DateArgument {
        DateArgument::Fields(
            entries
                .iter()
                .map(|(key, value)| ((*key).to_string(), value.clone()))
                .collect(),
        )
    }

    fn day(year: i64, month: i64, day: i64) -> DateArgument {
        table(&[
            ("year", Whole(year)),
            ("month", Whole(month)),
            ("day", Whole(day)),
        ])
    }

    fn refusal<T: std::fmt::Debug>(result: Result<T, DateError>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn test_a_date_takes_whole_floats_and_ignores_other_keys() {
        let value = table(&[
            ("year", Fraction(2027.0)),
            ("month", Whole(1)),
            ("day", Whole(2)),
            ("hour", Text("x".into())),
        ]);
        let read = date(&ScriptTime::default(), &value).unwrap();
        assert_eq!(Some(read), CalendarDate::new(2027, 1, 2));
    }

    #[test]
    fn test_a_bad_date_is_refused_by_the_name_of_what_is_wrong() {
        let time = ScriptTime::default();
        let cases = [
            (
                day(2027, 13, 1),
                "sys.time.date: expected value.month to be from 1 to 12",
            ),
            (
                day(2027, 4, 31),
                "sys.time.date: expected value.day to be from 1 to 30",
            ),
            (
                day(10_000, 1, 1),
                "sys.time.date: expected value.year to be from 1 to 9999",
            ),
        ];
        for (value, message) in cases {
            assert_eq!(refusal(date(&time, &value)), message);
        }
    }

    #[test]
    fn test_a_value_that_is_no_date_is_refused() {
        let time = ScriptTime::default();
        let cases = [
            (
                table(&[]),
                "sys.time.date: expected value.year to be a whole number",
            ),
            (
                DateArgument::Value(Fraction(1.5)),
                "sys.time.date: expected value to be a table of year, month and day or a whole number of Unix seconds",
            ),
            (
                DateArgument::Value(Whole(i64::MAX)),
                "sys.time.date: expected value to be an instant from year 1 to year 9999",
            ),
        ];
        for (value, message) in cases {
            assert_eq!(refusal(date(&time, &value)), message);
        }
    }

    #[test]
    fn test_add_and_days_between_name_their_arguments() {
        let today = day(2027, 1, 2);
        let text = DateArgument::Value(Text("2027-01-02".into()));
        assert_eq!(
            refusal(days_between(&today, &text)),
            "sys.time.days_between: expected to to be a table of year, month and day"
        );
        assert_eq!(
            refusal(add(&DateArgument::Value(Whole(0)), &table(&[]))),
            "sys.time.add: expected date to be a table of year, month and day"
        );
        for duration in [table(&[("day", Whole(1))]), DateArgument::Value(Absent)] {
            assert_eq!(
                refusal(add(&today, &duration)),
                "sys.time.add: expected duration to be a table of years, months, weeks and days and no other key"
            );
        }
        assert_eq!(
            refusal(add(&today, &table(&[("days", Fraction(0.5))]))),
            "sys.time.add: expected duration.days to be a whole number"
        );
        assert_eq!(
            refusal(add(&day(9999, 12, 31), &table(&[("days", Whole(1))]))),
            "sys.time.add: expected the result to be from year 1 to year 9999"
        );
    }
}
