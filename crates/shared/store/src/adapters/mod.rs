//! The stores: one over files, one that keeps nothing past the run.

mod file;
mod memory;

pub use file::{FileStore, saved_files};
pub use memory::MemoryStore;

use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;

/// The guard of `mutex`, also after a panic elsewhere: what it guards is changed whole.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tells the waiters of `clears` about one more clear.
fn tell_cleared(clears: &watch::Sender<u64>) {
    clears.send_modify(|count| *count = count.wrapping_add(1));
}
