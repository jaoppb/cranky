//! How both engines find a script library, and which libraries a module asked for.
use crate::adapters::shared::old_names::{Syntax, old_names};
use crate::ports::LibrarySourcePort;
use cranky_module_runtime::ports::{DeprecatedName, LibraryRecord};
use cranky_render::styling::domain::StyleSheetName;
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
    asked: LibraryRecord,
    /// The deprecated names of the libraries found and of what the module's metadata says.
    deprecated: Arc<Mutex<BTreeSet<DeprecatedName>>>,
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
            asked: LibraryRecord::default(),
            deprecated: Arc::default(),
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
        self.asked.insert(name);
        let source = self.source.library(name, self.extension)?;
        self.note(old_names(&source, self.syntax()));
        Some(source)
    }

    /// The language of the engine's scripts.
    fn syntax(&self) -> Syntax {
        if self.extension == "lua" {
            Syntax::Lua
        } else {
            Syntax::Rhai
        }
    }

    /// Records deprecated names the module was seen to use.
    pub(in crate::adapters) fn note(&self, names: impl IntoIterator<Item = DeprecatedName>) {
        locked(&self.deprecated).extend(names);
    }

    /// Records the deprecated names of the module's own `script`.
    pub(in crate::adapters) fn note_script(&self, script: &str) {
        self.note(old_names(script, self.syntax()));
    }

    /// The deprecated names of the script, of every library found and of every
    /// [`Self::note`], sorted.
    pub(in crate::adapters) fn deprecated(&self) -> Vec<DeprecatedName> {
        locked(&self.deprecated).iter().copied().collect()
    }

    /// Records the sheets the loaded library `name` declares.
    pub(in crate::adapters) fn declare(&self, name: &str, sheets: &[StyleSheetName]) {
        self.asked.declare(name, sheets);
    }

    /// The record of every name asked for, which later lookups keep filling.
    pub(in crate::adapters) fn asked(&self) -> LibraryRecord {
        self.asked.clone()
    }
}

/// `record`, even when a holder panicked.
fn locked<T>(record: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    record
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl std::fmt::Debug for Libraries {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Libraries")
            .field("extension", &self.extension)
            .field("asked", &self.asked.names())
            .finish_non_exhaustive()
    }
}
