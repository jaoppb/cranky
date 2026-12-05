//! What both engines publish as `signals.time`: one table with the local time's text, zone and
//! calendar fields, so a script reads them without parsing a string.
use cranky_time::LocalTime;

/// The `signals.time` table, serialised the same way into Lua and Rhai. `zone_name` is `None`
/// when the zone has no known database name, and reaches Lua as `nil` and Rhai as `()`.
#[derive(Debug, serde::Serialize)]
pub(super) struct TimeTable<'time> {
    rfc3339: String,
    zone_name: Option<&'time str>,
    abbreviation: &'time str,
    offset_seconds: i64,
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
}

impl<'time> TimeTable<'time> {
    /// The table for `time`.
    pub(super) fn new(time: &'time LocalTime) -> Self {
        Self {
            rfc3339: time.to_string(),
            zone_name: time.zone_name(),
            abbreviation: time.abbreviation(),
            offset_seconds: time.offset_seconds(),
            year: time.year(),
            month: time.month(),
            day: time.day(),
            hour: time.hour(),
            minute: time.minute(),
            second: time.second(),
        }
    }
}
