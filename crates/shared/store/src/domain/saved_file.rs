//! What one file of saved data is.
use super::OwnerName;

/// Whether a file holds the data of its owner or was set aside as unusable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileState {
    /// The data of the owner.
    Saved,
    /// A file that could not be used, kept as `.bad`.
    Bad,
}

/// One file of saved data, ordered by owner with the saved file before the bad one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SavedFile {
    owner: OwnerName,
    state: FileState,
    bytes: u64,
}

impl SavedFile {
    /// The file of `owner` that is `bytes` long.
    #[must_use]
    pub const fn new(owner: OwnerName, state: FileState, bytes: u64) -> Self {
        Self {
            owner,
            state,
            bytes,
        }
    }

    /// Whose file it is.
    #[must_use]
    pub const fn owner(&self) -> &OwnerName {
        &self.owner
    }

    /// Whether the file is used.
    #[must_use]
    pub const fn state(&self) -> FileState {
        self.state
    }

    /// The size of the file.
    #[must_use]
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }
}
