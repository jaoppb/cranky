//! `strftime` over a [`LocalTime`]: the C library's conversions in the C locale, so a script
//! prints the same text from every engine.
//!
//! A conversion is `%` and a letter, optionally with one flag between them: `-` drops the
//! padding, `_` pads with spaces, `0` pads with zeros and `^` upper-cases the text. Anything
//! this module does not know stays in the output as written.

use std::str::Chars;

use crate::civil::{self, SECONDS_PER_DAY};
use crate::local_time::LocalTime;

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// What a flag between `%` and the conversion asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flag {
    /// What the conversion does by itself.
    Default,
    /// `-`: no padding.
    NoPad,
    /// `_`: pad with spaces.
    Space,
    /// `0`: pad with zeros.
    Zero,
    /// `^`: upper-case the text.
    Upper,
}

impl Flag {
    /// The flag `symbol` spells, if it is one.
    const fn from_symbol(symbol: char) -> Option<Self> {
        match symbol {
            '-' => Some(Self::NoPad),
            '_' => Some(Self::Space),
            '0' => Some(Self::Zero),
            '^' => Some(Self::Upper),
            _ => None,
        }
    }
}

/// How a number is padded when no flag says otherwise.
#[derive(Clone, Copy, Debug)]
struct Padding {
    width: usize,
    fill: char,
}

const fn zeros(width: usize) -> Padding {
    Padding { width, fill: '0' }
}

const fn spaces(width: usize) -> Padding {
    Padding { width, fill: ' ' }
}

/// `time` written as `pattern` says.
#[must_use]
pub fn format(time: &LocalTime, pattern: &str) -> String {
    let mut text = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    while let Some(symbol) = chars.next() {
        if symbol == '%' {
            push_conversion(time, &mut chars, &mut text);
        } else {
            text.push(symbol);
        }
    }
    text
}

/// Reads the conversion after a `%` from `chars` and appends its text to `text`, or what was
/// written when it is not one.
fn push_conversion(time: &LocalTime, chars: &mut Chars<'_>, text: &mut String) {
    let Some(first) = chars.next() else {
        text.push('%');
        return;
    };
    let flag = Flag::from_symbol(first);
    let Some(letter) = flag.map_or(Some(first), |_| chars.next()) else {
        text.push('%');
        text.push(first);
        return;
    };
    if let Some(expanded) = expand(time, flag.unwrap_or(Flag::Default), letter) {
        text.push_str(&expanded);
    } else {
        text.push('%');
        text.push(first);
        if flag.is_some() {
            text.push(letter);
        }
    }
}

/// The text of the conversion `letter` with `flag`, or `None` when it is not a conversion.
fn expand(time: &LocalTime, flag: Flag, letter: char) -> Option<String> {
    if let Some(template) = template(letter) {
        return Some(format(time, template));
    }
    if let Some(word) = word(time, letter) {
        return Some(if flag == Flag::Upper {
            word.to_uppercase()
        } else {
            word
        });
    }
    let (value, padding) = number(time, letter)?;
    Some(pad(value, padding, flag))
}

/// The conversions that are shorthand for others.
const fn template(letter: char) -> Option<&'static str> {
    match letter {
        'c' => Some("%a %b %e %H:%M:%S %Y"),
        'D' | 'x' => Some("%m/%d/%y"),
        'F' => Some("%Y-%m-%d"),
        'r' => Some("%I:%M:%S %p"),
        'R' => Some("%H:%M"),
        'T' | 'X' => Some("%H:%M:%S"),
        _ => None,
    }
}

/// The conversions that print text: names, the zone and the characters that stand for
/// themselves.
fn word(time: &LocalTime, letter: char) -> Option<String> {
    let text = match letter {
        'a' => short(WEEKDAYS.get(weekday(time))?),
        'A' => (*WEEKDAYS.get(weekday(time))?).to_string(),
        'b' | 'h' => short(MONTHS.get(month_index(time))?),
        'B' => (*MONTHS.get(month_index(time))?).to_string(),
        'p' => meridiem(time).to_string(),
        'P' => meridiem(time).to_lowercase(),
        _ => return symbol(time, letter),
    };
    Some(text)
}

/// The zone and punctuation conversions: `%Z`, `%z`, `%n`, `%t` and `%%`.
fn symbol(time: &LocalTime, letter: char) -> Option<String> {
    match letter {
        'Z' => Some(time.abbreviation().to_string()),
        'z' => Some(numeric_offset(time)),
        'n' => Some("\n".to_string()),
        't' => Some("\t".to_string()),
        '%' => Some("%".to_string()),
        _ => None,
    }
}

/// The first three letters of `name`.
fn short(name: &str) -> String {
    name.chars().take(3).collect()
}

const fn meridiem(time: &LocalTime) -> &'static str {
    if time.hour() >= 12 { "PM" } else { "AM" }
}

/// `+hhmm` or `-hhmm`, the offset from UTC.
fn numeric_offset(time: &LocalTime) -> String {
    let sign = if time.offset_seconds() < 0 { '-' } else { '+' };
    let offset = time.offset_seconds().saturating_abs();
    let hours = offset.div_euclid(3600);
    let minutes = offset.rem_euclid(3600).div_euclid(60);
    format!("{sign}{hours:02}{minutes:02}")
}

/// `value` written with `padding`, or the one `flag` asks for.
fn pad(value: i64, padding: Padding, flag: Flag) -> String {
    let (width, fill) = match flag {
        Flag::NoPad => (0, '0'),
        Flag::Space => (padding.width, ' '),
        Flag::Zero => (padding.width, '0'),
        Flag::Default | Flag::Upper => (padding.width, padding.fill),
    };
    let digits = value.to_string();
    let missing = width.saturating_sub(digits.len());
    let mut text: String = std::iter::repeat_n(fill, missing).collect();
    text.push_str(&digits);
    text
}

/// The conversions that print a number, with the value and how it is padded.
fn number(time: &LocalTime, letter: char) -> Option<(i64, Padding)> {
    calendar_number(time, letter)
        .or_else(|| clock_number(time, letter))
        .or_else(|| week_number(time, letter))
}

const fn calendar_number(time: &LocalTime, letter: char) -> Option<(i64, Padding)> {
    match letter {
        'd' => Some((time.day(), zeros(2))),
        'e' => Some((time.day(), spaces(2))),
        'm' => Some((time.month(), zeros(2))),
        'y' => Some((time.year().rem_euclid(100), zeros(2))),
        'C' => Some((time.year().div_euclid(100), zeros(2))),
        'Y' => Some((time.year(), zeros(0))),
        'j' => Some((day_of_year(time), zeros(3))),
        _ => None,
    }
}

const fn clock_number(time: &LocalTime, letter: char) -> Option<(i64, Padding)> {
    match letter {
        'H' => Some((time.hour(), zeros(2))),
        'k' => Some((time.hour(), spaces(2))),
        'I' => Some((hour_12(time), zeros(2))),
        'l' => Some((hour_12(time), spaces(2))),
        'M' => Some((time.minute(), zeros(2))),
        'S' => Some((time.second(), zeros(2))),
        's' => Some((unix_seconds(time), zeros(0))),
        _ => None,
    }
}

fn week_number(time: &LocalTime, letter: char) -> Option<(i64, Padding)> {
    match letter {
        'u' => Some((iso_weekday(time), zeros(1))),
        'w' => Some((weekday_number(time), zeros(1))),
        'U' => Some((week_of_year(time, weekday_number(time)), zeros(2))),
        'W' => Some((
            week_of_year(time, iso_weekday(time).saturating_sub(1)),
            zeros(2),
        )),
        'V' => Some((iso_week(time).1, zeros(2))),
        'G' => Some((iso_week(time).0, zeros(0))),
        'g' => Some((iso_week(time).0.rem_euclid(100), zeros(2))),
        _ => None,
    }
}

const fn day_number(time: &LocalTime) -> i64 {
    civil::days_from_date(time.year(), time.month(), time.day())
}

/// 0 for Sunday to 6 for Saturday.
const fn weekday_number(time: &LocalTime) -> i64 {
    civil::weekday(day_number(time))
}

/// 1 for Monday to 7 for Sunday.
const fn iso_weekday(time: &LocalTime) -> i64 {
    match weekday_number(time) {
        0 => 7,
        other => other,
    }
}

fn weekday(time: &LocalTime) -> usize {
    usize::try_from(weekday_number(time)).unwrap_or_default()
}

fn month_index(time: &LocalTime) -> usize {
    usize::try_from(time.month().saturating_sub(1)).unwrap_or_default()
}

/// 1 to 12.
const fn hour_12(time: &LocalTime) -> i64 {
    match time.hour().rem_euclid(12) {
        0 => 12,
        hour => hour,
    }
}

/// 1 for the first of January.
const fn day_of_year(time: &LocalTime) -> i64 {
    let first = civil::days_from_date(time.year(), 1, 1);
    day_number(time).saturating_sub(first).saturating_add(1)
}

/// The seconds from 1970-01-01T00:00:00Z to the instant.
const fn unix_seconds(time: &LocalTime) -> i64 {
    day_number(time)
        .saturating_mul(SECONDS_PER_DAY)
        .saturating_add(time.hour().saturating_mul(3600))
        .saturating_add(time.minute().saturating_mul(60))
        .saturating_add(time.second())
        .saturating_sub(time.offset_seconds())
}

/// The week of the year, counting from the first Sunday or Monday (`days_since_week_start` is
/// how many days the day is past the start of its week), with the days before it in week 0.
const fn week_of_year(time: &LocalTime, days_since_week_start: i64) -> i64 {
    let day_index = day_of_year(time).saturating_sub(1);
    day_index
        .saturating_add(7)
        .saturating_sub(days_since_week_start)
        .div_euclid(7)
}

/// The ISO 8601 year and week the day is in.
fn iso_week(time: &LocalTime) -> (i64, i64) {
    let week = day_of_year(time)
        .saturating_sub(iso_weekday(time))
        .saturating_add(10)
        .div_euclid(7);
    let year = time.year();
    if week < 1 {
        let previous = year.saturating_sub(1);
        return (previous, weeks_in_year(previous));
    }
    if week > weeks_in_year(year) {
        return (year.saturating_add(1), 1);
    }
    (year, week)
}

/// 52, or 53 when the year has 53 ISO weeks.
fn weeks_in_year(year: i64) -> i64 {
    let ends_on = |candidate: i64| {
        candidate
            .saturating_add(candidate.div_euclid(4))
            .saturating_sub(candidate.div_euclid(100))
            .saturating_add(candidate.div_euclid(400))
            .rem_euclid(7)
    };
    if ends_on(year) == 4 || ends_on(year.saturating_sub(1)) == 3 {
        53
    } else {
        52
    }
}

#[cfg(test)]
mod tests;
