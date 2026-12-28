//! The record of the libraries a module's scripts asked for.
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};

/// The names of the libraries a module asked for, as they stand when read: clones share one
/// record, so a holder also sees the names asked for after it got its clone.
#[derive(Debug, Clone, Default)]
pub struct LibraryRecord(Arc<Mutex<BTreeSet<String>>>);

impl LibraryRecord {
    /// Records that the library `name` was asked for.
    pub fn insert(&self, name: &str) {
        self.locked().insert(name.to_owned());
    }

    /// Whether the library `name` has been asked for.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.locked().contains(name)
    }

    /// Every name asked for so far, sorted.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.locked().iter().cloned().collect()
    }

    /// The record, even when a holder panicked.
    fn locked(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clone_sees_the_names_recorded_after_it_was_made() {
        let record = LibraryRecord::default();
        let held = record.clone();

        record.insert("words");
        record.insert("options");
        record.insert("words");

        assert!(held.contains("words"));
        assert!(!held.contains("unused"));
        assert_eq!(held.names(), ["options", "words"]);
    }
}
