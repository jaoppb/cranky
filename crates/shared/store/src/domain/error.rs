//! Why a change is refused.
use std::path::PathBuf;

/// Why a name cannot be an owner's.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OwnerNameError {
    /// The name is over 64 characters.
    #[error("owner name {0:?} is over 64 characters")]
    TooLong(String),
    /// The name is empty, is `.` or `..`, or has a character outside `[A-Za-z0-9._-]`.
    #[error("owner name {0:?} must be 1 to 64 of A-Z, a-z, 0-9, '.', '_' and '-', not '.' or '..'")]
    Invalid(String),
}

/// Why an owner was not changed. A refused change leaves memory and file as they were.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The key is empty or over 128 bytes.
    #[error("key {key:?} must be 1 to 128 bytes")]
    Key {
        /// The key as given.
        key: String,
    },
    /// The value nests lists and maps over 16 deep.
    #[error("key {key:?}: the value nests over 16 deep")]
    TooDeep {
        /// The key the value was for.
        key: String,
    },
    /// The value holds a number that is infinite or not a number.
    #[error("key {key:?}: the value holds a number that is not finite")]
    NotFinite {
        /// The key the value was for.
        key: String,
    },
    /// With the value, the owner's file would be over 64 KiB.
    #[error("key {key:?}: the saved data would be over 64 KiB")]
    TooLarge {
        /// The key the value was for.
        key: String,
    },
    /// The owner is empty in memory, but a file of it could not be deleted; the deletion is tried
    /// again.
    #[error("cannot delete {path}: {source}")]
    NotDeleted {
        /// The file that is still there.
        path: PathBuf,
        /// Why it is.
        source: std::io::Error,
    },
}

/// Why the folder of saved data could not be listed.
#[derive(Debug, thiserror::Error)]
#[error("cannot list {path}: {source}")]
pub struct ListError {
    path: PathBuf,
    source: std::io::Error,
}

impl ListError {
    pub(crate) const fn new(path: PathBuf, source: std::io::Error) -> Self {
        Self { path, source }
    }
}
