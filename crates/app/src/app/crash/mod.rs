//! The local crash report of a bar that panics: a small text file in the instance's state
//! directory that the user can attach to a bug report. Nothing is uploaded.
//!
//! A panic hook writes the report and leaves a [`CrashEntry`] in a short process-wide list, which
//! the supervision of a panicked module reads to name the file in its log.

mod hook;
mod list;
mod prune;
mod report;

pub use hook::{crash_entries, install_crash_hook};
pub(in crate::app) use hook::{follow_wording, process_crash_list};
pub(in crate::app) use list::CrashList;
pub use list::{CrashEntry, CrashOutcome};
pub(in crate::app) use prune::prune_crash_reports;
