//! The ports of the image store: what renders ask, and how bytes are read.

use crate::domain::errors::ImageError;
use crate::domain::picture::{Lookup, Status};
use crate::domain::source::{ImageSrc, Location};
use tokio::sync::watch;

/// The pictures renders ask for by source. Implementations never block.
pub trait ImageStorePort: Send + Sync {
    /// What the store has for `src`; a source it does not know starts loading and is
    /// [`Lookup::Pending`].
    fn lookup(&self, src: &ImageSrc) -> Lookup;

    /// The state of `src` now, starting nothing.
    fn status(&self, src: &ImageSrc) -> Status;

    /// A counter that changes each time a load ends, well or not.
    fn settled(&self) -> watch::Receiver<u64>;
}

/// Reads the bytes of a location. Blocking: only called on the blocking pool.
pub trait ImageFetchPort: Send + Sync {
    /// The bytes `location` holds.
    ///
    /// # Errors
    /// [`ImageError::Read`] or [`ImageError::Fetch`] when they cannot be read, and
    /// [`ImageError::TooLarge`] when there are too many.
    fn fetch(&self, location: &Location) -> Result<Vec<u8>, ImageError>;
}

/// A store with no picture: every source is failed. What a pipeline uses when it is given none.
#[derive(Debug)]
pub struct NoImages {
    // Kept so the receivers `settled` hands out stay open: a closed watch reads as shutdown.
    settled: watch::Sender<u64>,
}

impl NoImages {
    /// A store that has nothing.
    #[must_use]
    pub fn new() -> Self {
        Self {
            settled: watch::channel(0).0,
        }
    }
}

impl Default for NoImages {
    fn default() -> Self {
        Self::new()
    }
}

impl ImageStorePort for NoImages {
    fn lookup(&self, _src: &ImageSrc) -> Lookup {
        Lookup::Failed
    }

    fn status(&self, _src: &ImageSrc) -> Status {
        Status::Failed
    }

    fn settled(&self) -> watch::Receiver<u64> {
        self.settled.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_images_fails_every_source_and_keeps_its_watch_open() {
        let store = NoImages::new();
        let src = ImageSrc::new("/a.png");
        assert_eq!(store.lookup(&src), Lookup::Failed);
        assert_eq!(store.status(&src), Status::Failed);
        assert!(store.settled().has_changed().is_ok());
    }
}
