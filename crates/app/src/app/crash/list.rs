//! The short process-wide list of what the panic hook did, and the count that bounds it.

use cranky_primitives::ModuleId;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, TryLockError};

/// How many panics of a process each get a report attempt and a list entry.
pub(super) const LIMIT: usize = 5;

/// What became of the report of one panic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrashOutcome {
    /// The report is the file at this path.
    Written(PathBuf),
    /// No report was written, for this reason.
    NotWritten(String),
}

/// One panic the hook handled: the module it happened in and what became of its report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashEntry {
    module: Option<ModuleId>,
    label: String,
    outcome: CrashOutcome,
}

impl CrashEntry {
    /// The entry of a panic in the module `module` shown as `label`, `None` outside any module.
    #[must_use]
    pub const fn new(module: Option<ModuleId>, label: String, outcome: CrashOutcome) -> Self {
        Self {
            module,
            label,
            outcome,
        }
    }

    /// The module the panic happened in, `None` for a panic outside any module.
    #[must_use]
    pub const fn module(&self) -> Option<ModuleId> {
        self.module
    }

    /// The module as the report names it: its key, or `unknown`.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// What became of the report.
    #[must_use]
    pub const fn outcome(&self) -> &CrashOutcome {
        &self.outcome
    }
}

/// The panics handled so far, the entries of the first [`LIMIT`] of them and how many of those
/// entries were dropped because the list was busy.
#[derive(Debug)]
pub(in crate::app) struct CrashList {
    handled: AtomicUsize,
    dropped: AtomicUsize,
    entries: Mutex<Vec<CrashEntry>>,
}

impl CrashList {
    pub(in crate::app) const fn new() -> Self {
        Self {
            handled: AtomicUsize::new(0),
            dropped: AtomicUsize::new(0),
            entries: Mutex::new(Vec::new()),
        }
    }

    /// Counts one more panic and returns its number from 1, or `None` once past the limit.
    pub(super) fn admit(&self) -> Option<usize> {
        let number = self
            .handled
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        (number <= LIMIT).then_some(number)
    }

    /// Adds `entry`; skipped when the list is busy or poisoned, since the hook never waits. An
    /// entry dropped by a busy list is counted.
    pub(in crate::app) fn record(&self, entry: CrashEntry) {
        match self.entries.try_lock() {
            Ok(mut entries) => entries.push(entry),
            Err(TryLockError::WouldBlock) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
            }
            Err(TryLockError::Poisoned(_)) => {}
        }
    }

    /// Every entry, in the order of the panics.
    pub(super) fn entries(&self) -> Vec<CrashEntry> {
        self.entries
            .lock()
            .map_or_else(|_| Vec::new(), |entries| entries.clone())
    }

    /// Removes and returns the entry of module `id`, the oldest first.
    fn take(&self, id: ModuleId) -> Option<CrashEntry> {
        let mut entries = self.entries.lock().ok()?;
        let position = entries.iter().position(|entry| entry.module == Some(id))?;
        Some(entries.remove(position))
    }

    /// What the log says about the report of the panic of module `id`: the path, or
    /// `no report written: <reason>`. The entry is taken, so a second ask finds none.
    pub(in crate::app) fn note_for(&self, id: ModuleId) -> String {
        match self.take(id).map(|entry| entry.outcome) {
            Some(CrashOutcome::Written(path)) => path.display().to_string(),
            Some(CrashOutcome::NotWritten(reason)) => format!("no report written: {reason}"),
            None => format!("no report written: {}", self.missing_reason()),
        }
    }

    /// Why there is no entry: the limit was passed, a busy list dropped one (of whichever
    /// module), or none was recorded.
    fn missing_reason(&self) -> &'static str {
        if self.handled.load(Ordering::Relaxed) > LIMIT {
            LIMIT_REACHED
        } else if self.dropped.load(Ordering::Relaxed) > 0 {
            "the crash list was busy"
        } else {
            "no entry recorded"
        }
    }
}

/// The reason of a panic past the limit.
pub(super) const LIMIT_REACHED: &str = "limit of 5 reached";

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u32, outcome: CrashOutcome) -> CrashEntry {
        CrashEntry::new(Some(ModuleId::new(id)), format!("main/m{id}"), outcome)
    }

    fn written(path: &str) -> CrashOutcome {
        CrashOutcome::Written(PathBuf::from(path))
    }

    /// Poisons the entries of `list` the way a panic of a thread holding them does.
    fn poison(list: &CrashList) {
        let holder = |list: &CrashList| {
            let _held = list.entries.lock().unwrap();
            panic!("poison");
        };
        let outcome = std::thread::scope(|scope| scope.spawn(|| holder(list)).join());
        assert!(outcome.is_err());
    }

    #[test]
    fn test_only_the_first_five_panics_are_admitted() {
        let list = CrashList::new();

        let numbers: Vec<_> = (0..7).map(|_| list.admit()).collect();

        assert_eq!(
            numbers,
            [Some(1), Some(2), Some(3), Some(4), Some(5), None, None]
        );
    }

    #[test]
    fn test_a_written_entry_is_taken_by_its_module_id_once() {
        let list = CrashList::new();
        list.record(entry(1, written("/state/crash-1-2-1.txt")));
        list.record(entry(2, written("/state/crash-1-2-2.txt")));

        assert_eq!(list.note_for(ModuleId::new(2)), "/state/crash-1-2-2.txt");
        assert_eq!(list.entries().len(), 1);
        assert_eq!(
            list.note_for(ModuleId::new(2)),
            "no report written: no entry recorded"
        );
    }

    #[test]
    fn test_a_failed_entry_gives_its_reason() {
        let list = CrashList::new();
        list.record(entry(
            4,
            CrashOutcome::NotWritten("write failed: permission denied".to_owned()),
        ));

        assert_eq!(
            list.note_for(ModuleId::new(4)),
            "no report written: write failed: permission denied"
        );
    }

    #[test]
    fn test_no_entry_after_the_limit_says_so() {
        let list = CrashList::new();
        for _ in 0..6 {
            let _ = list.admit();
        }

        assert_eq!(
            list.note_for(ModuleId::new(1)),
            "no report written: limit of 5 reached"
        );
    }

    #[test]
    fn test_a_panic_outside_a_module_is_never_taken() {
        let list = CrashList::new();
        list.record(CrashEntry::new(
            None,
            "unknown".to_owned(),
            written("/state/crash-1-2-1.txt"),
        ));

        let _ = list.note_for(ModuleId::new(0));

        assert_eq!(list.entries().len(), 1);
    }

    #[test]
    fn test_a_busy_list_skips_the_entry_without_waiting() {
        let list = CrashList::new();
        let held = list.entries.lock().unwrap();

        list.record(entry(1, written("/state/a.txt")));

        drop(held);
        assert_eq!(list.entries().len(), 0);
        assert_eq!(
            list.note_for(ModuleId::new(1)),
            "no report written: the crash list was busy"
        );
    }

    #[test]
    fn test_the_limit_is_named_over_a_dropped_entry() {
        let list = CrashList::new();
        let held = list.entries.lock().unwrap();
        list.record(entry(1, written("/state/a.txt")));
        drop(held);
        for _ in 0..6 {
            let _ = list.admit();
        }

        assert_eq!(
            list.note_for(ModuleId::new(1)),
            "no report written: limit of 5 reached"
        );
    }

    #[test]
    fn test_a_poisoned_list_is_skipped_and_reads_as_empty() {
        let list = CrashList::new();
        poison(&list);

        list.record(entry(1, written("/state/a.txt")));

        assert_eq!(list.entries().len(), 0);
        assert_eq!(
            list.note_for(ModuleId::new(1)),
            "no report written: no entry recorded"
        );
    }
}
