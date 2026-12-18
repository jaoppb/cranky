//! Why a picture could not be loaded.

use std::path::PathBuf;

/// Why a picture could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    /// The source is not a `file://` URL, an absolute path or an `https://` URL.
    #[error("unsupported image source {0:?}")]
    Unsupported(String),
    /// The file could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// The file that failed.
        path: PathBuf,
        /// What the operating system said.
        source: std::io::Error,
    },
    /// The source is bigger than the accepted size.
    #[error("image source is larger than {limit} bytes")]
    TooLarge {
        /// The accepted size in bytes.
        limit: u64,
    },
    /// The https request failed.
    #[error("cannot fetch {url}: {reason}")]
    Fetch {
        /// The URL that failed.
        url: String,
        /// What went wrong.
        reason: String,
    },
    /// The bytes are not a picture the decoders understand.
    #[error("cannot decode the image: {0}")]
    Decode(String),
}
