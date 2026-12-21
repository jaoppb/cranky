//! One line of a stats file: the cost of one module over one interval, as JSON.
//!
//! The shape is a contract from the first release: keys may be added later, never renamed, and
//! `v` changes only for an incompatible line. Keys come out in the order of the fields, and the
//! maps are sorted by name, so the same numbers always give the same text.
use serde::Serialize;
use std::collections::BTreeMap;

/// The version of the line format, the `v` of every line.
const VERSION: u32 = 1;

/// How often a stage ran in the interval and the time it took in all, in microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(super) struct Stage {
    pub(super) count: u64,
    pub(super) total_us: u64,
}

/// What one output did in the interval; a count that is zero is `None` and an empty stage list
/// is left out, so neither is written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(super) struct Row {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) renders: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) skipped: Option<u64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) stages: BTreeMap<&'static str, Stage>,
}

impl Row {
    /// Whether the output did nothing in the interval.
    pub(super) fn is_idle(&self) -> bool {
        self.renders.is_none() && self.skipped.is_none() && self.stages.is_empty()
    }
}

/// The line of one `<bar>/<module>` entry for one interval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Line {
    #[serde(rename = "v")]
    version: u32,
    pub(super) start: i64,
    pub(super) interval_s: u64,
    pub(super) module: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) refreshes: BTreeMap<&'static str, u64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) script_errors: BTreeMap<&'static str, u64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) monitors: BTreeMap<String, Row>,
}

impl Line {
    /// A line of `module` for the interval of `interval_s` seconds that began at `start`, with
    /// nothing in it yet.
    pub(super) const fn new(start: i64, interval_s: u64, module: String) -> Self {
        Self {
            version: VERSION,
            start,
            interval_s,
            module,
            refreshes: BTreeMap::new(),
            script_errors: BTreeMap::new(),
            monitors: BTreeMap::new(),
        }
    }

    /// Whether the entry did nothing in the interval, so that no line is written.
    pub(super) fn is_idle(&self) -> bool {
        self.refreshes.is_empty() && self.script_errors.is_empty() && self.monitors.is_empty()
    }

    /// The compact JSON of the line followed by the newline that ends it.
    pub(super) fn to_text(&self) -> Result<String, serde_json::Error> {
        let mut text = serde_json::to_string(self)?;
        text.push('\n');
        Ok(text)
    }
}
