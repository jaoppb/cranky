//! Always-on counters of what each module's render passes cost: per `<bar>/<module>` entry, per
//! output, nine named segments of a pass with a count, a total and a lifetime maximum.
mod entry;
mod pass;
mod rows;
mod script_error;
mod segment;
mod stage;
mod table;

pub use entry::ModuleStats;
pub use pass::{PassEnd, PassTimings};
pub use rows::{MonitorStats, SegmentStats};
pub use script_error::ScriptErrorKind;
pub use segment::Segment;
pub use stage::{Stage, StageGuard};
pub use table::{StatsKey, StatsTable};
