//! The recorder of module costs: with `[stats] record = true` it appends, every
//! `interval_secs`, one JSON line per module that did something to `stats-<YYYY-MM-DD>.jsonl`
//! in the instance's state directory.
//!
//! It is a task of its own rather than a part of the application, because on a signal the
//! application is dropped before the shutdown point and the last interval must still be
//! written. [`spawn`] starts it, and [`RecorderHandle::finish`] stops it with the partial
//! interval written.
mod breaker;
mod collector;
mod files;
mod job;
mod line;
mod moment;
mod recorder;
mod retention;
mod task;
#[cfg(test)]
mod tests;

pub(in crate::app) use task::{RecorderHandle, spawn};
