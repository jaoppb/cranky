//! The store that keeps each owner in `<state dir>/data/<owner>.json`.

mod disk;
mod folder;
mod owner;
mod writer;

use crate::domain::{ListError, OwnerName};
use crate::ports::{OwnerStore, Store};
pub use folder::saved_files;
use owner::FileOwner;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use writer::Writer;

/// The folder of the state directory that holds the files.
const FOLDER: &str = "data";

/// Where the store reads the time, so a test can control it.
trait Clock: Send + Sync {
    fn now(&self) -> Instant;
}

struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// The store over files, which writes a change shortly after it is made.
///
/// A change is in memory at once and written by a thread of the store's own, which starts with
/// the first change. [`Self::stop`], which dropping the store also calls, writes what is pending.
#[derive(Debug)]
pub struct FileStore {
    writer: Arc<Writer>,
}

impl FileStore {
    /// A store under `state_dir`. Nothing is read, created or started until an owner is used.
    #[must_use]
    pub fn new(state_dir: &Path) -> Self {
        let writer = Writer::new(state_dir.join(FOLDER), Box::new(SystemClock));
        Self {
            writer: Arc::new(writer),
        }
    }

    /// Ends the writer thread and writes what is pending, once, even while a failed write is
    /// waiting to be tried again. A change made later stays in memory.
    pub fn stop(&self) {
        self.writer.stop();
    }
}

impl Store for FileStore {
    fn open(&self, owner: &OwnerName) -> Arc<dyn OwnerStore> {
        let file = self.writer.file(owner);
        Arc::new(FileOwner::new(file, Arc::clone(&self.writer)))
    }

    fn owners(&self) -> Result<BTreeSet<OwnerName>, ListError> {
        let on_disk = folder::list(self.writer.folder())?;
        let mut owners = self.writer.holding();
        owners.extend(on_disk.iter().map(|file| file.owner().clone()));
        Ok(owners)
    }
}

impl Drop for FileStore {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests;
