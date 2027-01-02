//! One owner of the file store: its data, what is still to be done on disk, and the handle.
use super::disk::{self, Disk, DiskError, Paths};
use super::writer::Writer;
use crate::adapters::{lock, tell_cleared};
use crate::domain::{Change, Document, Pending, StoreError, Value};
use crate::ports::OwnerStore;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::watch;

/// The deletion of the files of a clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Purge {
    #[default]
    Done,
    Owed,
}

#[derive(Debug, Default)]
struct State {
    document: Document,
    pending: Option<Pending>,
    purge: Purge,
}

impl State {
    fn due(&self, now: Instant) -> Option<Instant> {
        match self.purge {
            Purge::Owed => Some(now),
            Purge::Done => self.pending.map(Pending::due),
        }
    }

    /// Makes `edit` to the document and, when it altered something, notes it as changed at `now`.
    fn edit(
        &mut self,
        edit: impl FnOnce(&mut Document) -> Result<Change, StoreError>,
        now: Instant,
    ) -> Result<Change, StoreError> {
        let change = edit(&mut self.document)?;
        if change == Change::Altered {
            self.pending = Some(Pending::changed(self.pending, now));
        }
        Ok(change)
    }
}

/// The data of one owner and the files it belongs in.
#[derive(Debug)]
pub(super) struct OwnerFile {
    paths: Paths,
    state: Mutex<State>,
    clears: watch::Sender<u64>,
}

impl OwnerFile {
    pub(super) fn new(paths: Paths, document: Document) -> Self {
        let state = State {
            document,
            ..State::default()
        };
        Self {
            paths,
            state: Mutex::new(state),
            clears: watch::Sender::default(),
        }
    }

    /// Whether anything is saved in memory.
    pub(super) fn holds_data(&self) -> bool {
        !lock(&self.state).document.is_empty()
    }

    /// When the disk next has to be touched for this owner, `None` when it holds what memory
    /// does. A deletion that is owed is due `now`.
    pub(super) fn due(&self, now: Instant) -> Option<Instant> {
        lock(&self.state).due(now)
    }

    /// Does what is owed on disk: the deletion of a clear, then the write of the changes. What
    /// fails stays owed. The caller holds the writer's disk lock.
    pub(super) fn flush(&self) -> Result<Disk, DiskError> {
        let purged = self.purge_if_owed()?;
        let Some((pending, bytes)) = self.take_pending() else {
            return Ok(purged);
        };
        let written = bytes.map_or_else(
            || disk::remove(&self.paths.data),
            |bytes| disk::replace(&self.paths, &bytes),
        );
        if written.is_err() {
            self.owe(pending);
        }
        written.map(|disk| purged.and(disk))
    }

    /// Keeps the changes of a write that failed, unless newer ones are waiting.
    fn owe(&self, pending: Pending) {
        let mut state = lock(&self.state);
        state.pending = state.pending.or(Some(pending));
    }

    /// The changes to write with the bytes of the file, `None` for the bytes of an empty owner,
    /// which has no file.
    fn take_pending(&self) -> Option<(Pending, Option<Vec<u8>>)> {
        let mut state = lock(&self.state);
        let pending = state.pending.take()?;
        let bytes = (!state.document.is_empty()).then(|| state.document.encode());
        drop(state);
        Some((pending, bytes))
    }

    fn purge_if_owed(&self) -> Result<Disk, DiskError> {
        if lock(&self.state).purge == Purge::Done {
            return Ok(Disk::Untouched);
        }
        self.delete_files()
    }

    /// Deletes the three files; every one is tried, and the first failure is returned.
    fn delete_files(&self) -> Result<Disk, DiskError> {
        let paths = &self.paths;
        let removed = [&paths.data, &paths.bad, &paths.temporary].map(|path| disk::remove(path));
        let touched = removed
            .into_iter()
            .try_fold(Disk::Untouched, |sum, outcome| {
                outcome.map(|disk| sum.and(disk))
            })?;
        lock(&self.state).purge = Purge::Done;
        Ok(touched)
    }

    /// Empties memory and tells the waiters; the files are still to be deleted.
    fn forget(&self) {
        self.empty();
        tell_cleared(&self.clears);
    }

    fn empty(&self) {
        let mut state = lock(&self.state);
        state.document.clear();
        state.pending = None;
        state.purge = Purge::Owed;
    }
}

/// The handle on one owner of the file store.
pub(super) struct FileOwner {
    file: Arc<OwnerFile>,
    writer: Arc<Writer>,
}

impl FileOwner {
    pub(super) const fn new(file: Arc<OwnerFile>, writer: Arc<Writer>) -> Self {
        Self { file, writer }
    }

    /// Makes `edit` to the document and, when it altered something, has it written.
    fn edit(
        &self,
        edit: impl FnOnce(&mut Document) -> Result<Change, StoreError>,
    ) -> Result<(), StoreError> {
        let now = self.writer.now();
        let altered = lock(&self.file.state).edit(edit, now)?;
        if altered == Change::Altered {
            Writer::wake(&self.writer);
        }
        Ok(())
    }
}

impl OwnerStore for FileOwner {
    fn get(&self, key: &str) -> Option<Value> {
        lock(&self.file.state).document.get(key)
    }

    fn set(&self, key: &str, value: Value) -> Result<(), StoreError> {
        self.edit(|document| document.set(key, value))
    }

    fn delete(&self, key: &str) -> Result<(), StoreError> {
        self.edit(|document| document.delete(key))
    }

    fn clear(&self) -> Result<(), StoreError> {
        // Before the disk lock, which a write in progress holds: it ends before the deletion.
        self.file.forget();
        // Only if still owed: the writer may have deleted them and written a newer change since.
        let deleted = self.writer.attempt(|| self.file.purge_if_owed());
        deleted.map_err(|error| {
            Writer::wake(&self.writer);
            not_deleted(error)
        })
    }

    fn cleared(&self) -> watch::Receiver<u64> {
        self.file.clears.subscribe()
    }
}

fn not_deleted(error: DiskError) -> StoreError {
    let (path, source) = match error {
        DiskError::Delete { path, source } | DiskError::Write { path, source } => (path, source),
        DiskError::Folder(error) => (std::path::PathBuf::new(), std::io::Error::other(error)),
    };
    StoreError::NotDeleted { path, source }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::OwnerName;

    #[test]
    fn test_a_clear_keeps_what_was_saved_and_written_after_it_emptied_the_owner() {
        let home = cranky_test_utils::TestHome::new("store-owner");
        let owner = OwnerName::parse("clock").unwrap();
        // A folder below the home, as in the bar: its parent must be the user's, `/tmp` is not.
        let folder = home.path().join("data");
        let file = OwnerFile::new(Paths::for_owner(&folder, &owner), Document::default());
        file.forget();
        let set = |document: &mut Document| document.set("k", Value::Null);
        lock(&file.state).edit(set, Instant::now()).unwrap();
        file.flush().unwrap();

        file.purge_if_owed().unwrap();

        assert!(file.paths.data.exists());
    }
}
