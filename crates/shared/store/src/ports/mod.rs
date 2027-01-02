//! What a part of Cranky that keeps data asks of a store.
use crate::domain::{ListError, OwnerName, StoreError, Value};
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::sync::watch;

/// Where saved data is kept, one handle per owner.
pub trait Store: Send + Sync {
    /// The handle on the data of `owner`. The first open of an owner may read the disk, on the
    /// caller's thread.
    fn open(&self, owner: &OwnerName) -> Arc<dyn OwnerStore>;

    /// The owners that have something saved: a file, or data not written yet.
    ///
    /// # Errors
    ///
    /// Returns a [`ListError`] when the saved files cannot be listed.
    fn owners(&self) -> Result<BTreeSet<OwnerName>, ListError>;
}

/// The data of one owner. No call but [`Self::clear`] waits for the disk.
pub trait OwnerStore: Send + Sync {
    /// A copy of the value under `key`, `None` when there is none.
    fn get(&self, key: &str) -> Option<Value>;

    /// Saves `value` under `key`.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`], changing nothing, for a key or a value that cannot be saved.
    fn set(&self, key: &str, value: Value) -> Result<(), StoreError>;

    /// Removes `key`; a key that is not there is no error.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Key`] for a key no value can be saved under.
    fn delete(&self, key: &str) -> Result<(), StoreError>;

    /// Removes everything the owner saved, deletes its files and tells [`Self::cleared`].
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotDeleted`] when a file stays; the owner is empty in memory and
    /// the waiters are told all the same, and the deletion is tried again.
    fn clear(&self) -> Result<(), StoreError>;

    /// A count of the clears of this owner: `changed` on it resolves after a clear made since
    /// the call, or since the last `changed`, however late it is awaited.
    fn cleared(&self) -> watch::Receiver<u64>;
}
