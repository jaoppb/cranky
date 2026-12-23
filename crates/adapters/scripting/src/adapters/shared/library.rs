//! How both engines find a script library, and which libraries a module asked for.
use crate::ports::LibrarySourcePort;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// A source that has no library, for an engine built without one.
#[derive(Debug)]
pub(in crate::adapters) struct NoLibraries;

impl LibrarySourcePort for NoLibraries {
    fn library(&self, _name: &str, _extension: &str) -> Option<String> {
        None
    }
}

/// The libraries one module of one engine can import; clones share the record of the names asked
/// for.
#[derive(Clone)]
pub(in crate::adapters) struct Libraries {
    source: Arc<dyn LibrarySourcePort>,
    extension: &'static str,
    asked: Arc<Mutex<BTreeSet<String>>>,
}

impl Libraries {
    /// The libraries of `source` with the engine's `extension`.
    pub(in crate::adapters) fn new(
        source: Arc<dyn LibrarySourcePort>,
        extension: &'static str,
    ) -> Self {
        Self {
            source,
            extension,
            asked: Arc::default(),
        }
    }

    /// No libraries at all.
    pub(in crate::adapters) fn none(extension: &'static str) -> Self {
        Self::new(Arc::new(NoLibraries), extension)
    }

    /// The extension of the engine's script files.
    pub(in crate::adapters) const fn extension(&self) -> &'static str {
        self.extension
    }

    /// The source of the library `name`. The name is recorded whether or not the library was
    /// found, so that creating a missing one later reloads the module.
    pub(in crate::adapters) fn source_of(&self, name: &str) -> Option<String> {
        self.locked().insert(name.to_owned());
        self.source.library(name, self.extension)
    }

    /// Every name asked for, sorted.
    pub(in crate::adapters) fn asked(&self) -> Vec<String> {
        self.locked().iter().cloned().collect()
    }

    /// The record, even when a holder panicked.
    fn locked(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl std::fmt::Debug for Libraries {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Libraries")
            .field("extension", &self.extension)
            .field("asked", &self.asked())
            .finish_non_exhaustive()
    }
}
