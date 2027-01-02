//! The local time Cranky shows, computed in safe Rust with no dependencies.
//!
//! A [`Clock`] finds the system time zone the way the C library does: the `TZ`
//! variable when it is set, `/etc/localtime` otherwise. It reads the zone again
//! on every call, so a zone change is seen without a restart. It never fails:
//! every [`LocalTime`] names the [`Source`] its zone came from, down to UTC
//! when nothing else can be read.

mod calendar_date;
pub mod civil;
mod clock;
pub mod environment;
mod local_time;
pub mod posix_parse;
pub mod posix_rule;
pub mod strftime;
pub mod tzif;
pub mod utc;
pub mod zone;

pub use calendar_date::{CalendarDate, DateDuration, YEARS};
pub use clock::Clock;
pub use environment::Environment;
pub use local_time::{LocalTime, Source};
pub use utc::UtcDate;

#[cfg(test)]
pub mod test_support;
