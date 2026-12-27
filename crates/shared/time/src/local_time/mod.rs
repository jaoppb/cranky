//! A local date and time, and the text scripts receive for it.

use std::fmt;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::civil::{self, SECONDS_PER_DAY};
use crate::environment::Located;
use crate::zone::Zone;

/// 0001-01-01T00:00:00 and 9999-12-31T23:59:59, in seconds from 1970. Local
/// times are kept between them so that a year always has four digits.
const FIRST_SECOND: i64 = -62_135_596_800;
const LAST_SECOND: i64 = 253_402_300_799;

/// Where the time zone of a [`LocalTime`] came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The `TZ` variable.
    TzVariable,
    /// The local time file, with `TZ` unset.
    Localtime,
    /// The local time file, because `TZ` is set to something unusable.
    LocaltimeAfterInvalidTz,
    /// The zone of an earlier call, because the source it came from can no
    /// longer be read. That source is `TZ`, or the local time file, with `TZ`
    /// unset or unusable.
    Previous,
    /// Nothing could be read: the time is in UTC.
    Utc,
}

/// A date and time in a time zone.
///
/// Its text form is RFC 3339 in whole seconds with a numeric offset, always 25
/// bytes long: `2026-11-18T08:06:40-03:00`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalTime {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    subsec_millis: u32,
    offset_seconds: i64,
    unix_seconds: i64,
    abbreviation: String,
    /// The zone it was read in, to tell the time of another instant in it.
    located: Arc<Located>,
    source: Source,
}

impl LocalTime {
    /// An instant, given in seconds from 1970, in UTC.
    #[must_use]
    pub fn utc(unix_seconds: i64) -> Self {
        Self::in_zone(unix_seconds, &Located::unnamed(Zone::utc()), Source::Utc)
    }

    pub(crate) fn at_instant(now: SystemTime, located: &Located, source: Source) -> Self {
        // A clock set before 1970 is read as 1970.
        let since_epoch = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let seconds = i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX);
        Self {
            subsec_millis: since_epoch.subsec_millis(),
            ..Self::in_zone(seconds, located, source)
        }
    }

    /// The local time at the start of the second `instant`, with no milliseconds.
    fn in_zone(instant: i64, located: &Located, source: Source) -> Self {
        let moment = located
            .zone
            .at_instant(instant.clamp(FIRST_SECOND, LAST_SECOND));
        let local = moment
            .unix_seconds
            .saturating_add(moment.kind.offset)
            .clamp(FIRST_SECOND, LAST_SECOND);
        let date = civil::date_from_days(local.div_euclid(SECONDS_PER_DAY));
        let second_of_day = local.rem_euclid(SECONDS_PER_DAY);
        Self {
            year: date.year,
            month: date.month,
            day: date.day,
            hour: second_of_day.div_euclid(3600),
            minute: second_of_day.rem_euclid(3600).div_euclid(60),
            second: second_of_day
                .rem_euclid(60)
                .saturating_add(moment.leap_second.extra_seconds()),
            subsec_millis: 0,
            offset_seconds: moment.kind.offset,
            unix_seconds: instant.clamp(FIRST_SECOND, LAST_SECOND),
            abbreviation: moment.kind.abbreviation,
            located: Arc::new(located.clone()),
            source,
        }
    }

    /// 1 to 9999: local times are clamped to that range so the year always has four digits.
    #[must_use]
    pub const fn year(&self) -> i64 {
        self.year
    }

    /// 1 to 12.
    #[must_use]
    pub const fn month(&self) -> i64 {
        self.month
    }

    /// 1 to 31.
    #[must_use]
    pub const fn day(&self) -> i64 {
        self.day
    }

    /// 0 to 23.
    #[must_use]
    pub const fn hour(&self) -> i64 {
        self.hour
    }

    /// 0 to 59.
    #[must_use]
    pub const fn minute(&self) -> i64 {
        self.minute
    }

    /// 0 to 59, or 60 during an inserted leap second.
    #[must_use]
    pub const fn second(&self) -> i64 {
        self.second
    }

    /// The milliseconds past the whole second.
    #[must_use]
    pub const fn subsec_millis(&self) -> u32 {
        self.subsec_millis
    }

    /// Seconds east of UTC.
    #[must_use]
    pub const fn offset_seconds(&self) -> i64 {
        self.offset_seconds
    }

    /// The instant, in whole seconds since the Unix epoch, whatever the zone.
    #[must_use]
    pub const fn unix_seconds(&self) -> i64 {
        self.unix_seconds
    }

    /// The short name of the local time in force, such as `WEST` or `-03`.
    #[must_use]
    pub fn abbreviation(&self) -> &str {
        &self.abbreviation
    }

    /// The name of the zone in the zone database, such as `Europe/Lisbon`.
    /// Known when `TZ` holds a name, or the local time file is a link into a
    /// database.
    #[must_use]
    pub fn zone_name(&self) -> Option<&str> {
        self.located.name.as_deref()
    }

    /// The local time of the instant `unix_seconds` in the same zone as this one, with the
    /// daylight saving in force at that instant.
    #[must_use]
    pub fn at_second(&self, unix_seconds: i64) -> Self {
        Self::in_zone(unix_seconds, &self.located, self.source)
    }

    /// The time written as `pattern` says, in the C locale.
    ///
    /// The conversions are those of C's `strftime` (`%a %A %b %B %c %C %d %D %e %F %g %G %h %H %I
    /// %j %k %l %m %M %n %p %P %r %R %s %S %t %T %u %U %V %w %W %x %X %y %Y %z %Z %%`), with the
    /// flags `-` (no padding), `_` (spaces), `0` (zeros) and `^` (upper case). Text that is not a
    /// conversion is kept as written.
    #[must_use]
    pub fn format(&self, pattern: &str) -> String {
        crate::strftime::format(self, pattern)
    }

    /// Where the zone was read from, or which fallback gave it.
    #[must_use]
    pub const fn source(&self) -> Source {
        self.source
    }
}

impl fmt::Display for LocalTime {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.offset_seconds < 0 { '-' } else { '+' };
        let offset = self.offset_seconds.saturating_abs();
        write!(
            formatter,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
            self.year,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
            offset.div_euclid(3600),
            offset.rem_euclid(3600).div_euclid(60),
        )
    }
}

#[cfg(test)]
mod tests;
