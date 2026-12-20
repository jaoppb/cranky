use std::path::PathBuf;
use thiserror::Error;

/// Why a directory could not be made private to the user.
#[derive(Error, Debug)]
pub enum PrivateDirError {
    /// The directory cannot be created, inspected or made private.
    #[error("cannot prepare the directory {path}: {source}")]
    Directory {
        /// The directory.
        path: PathBuf,
        /// What went wrong.
        source: std::io::Error,
    },
    /// The directory exists but is not a directory, or belongs to someone else.
    #[error("{path} is not a directory of yours, so cranky will not keep its files there")]
    Unsafe {
        /// The directory.
        path: PathBuf,
    },
}
