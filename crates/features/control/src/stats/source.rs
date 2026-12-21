//! Who answers `module.stats`.
use crate::domain::Reply;

/// What answers `module.stats` for a bar, from any thread.
///
/// A source reads shared counters and never waits on the bar's runtime, which is the point: it
/// answers while the bar is frozen.
pub trait StatsSource: Send + Sync {
    /// The reply to `module.stats` for the module called `name`, or for every module without one.
    ///
    /// # Errors
    ///
    /// Returns the error reply of the command: `unknown_module` for a name with no counters, or
    /// `reply_too_large` when the answer does not fit in one line.
    fn stats(&self, name: Option<&str>) -> Reply;
}
