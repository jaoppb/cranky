use super::decode::decode;
use crate::domain::cache::Cache;
use crate::domain::errors::ImageError;
use crate::domain::picture::{Lookup, Picture, Status};
use crate::domain::shelf::PictureShelf;
use crate::domain::source::ImageSrc;
use crate::ports::{ImageFetchPort, ImageStorePort};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tokio::sync::watch;

struct Inner {
    cache: Mutex<Cache>,
    fetcher: Arc<dyn ImageFetchPort>,
    settled: watch::Sender<u64>,
    runtime: tokio::runtime::Handle,
}

/// A store that loads the pictures it is asked for on the blocking pool, keeps the most
/// recently used ones and wakes whoever listens to [`ImageStorePort::settled`] when a load ends.
#[derive(Clone)]
pub struct LoadingImageStore {
    inner: Arc<Inner>,
    shelf: PictureShelf,
}

impl LoadingImageStore {
    /// A store that reads through `fetcher`.
    ///
    /// Must be called inside the Tokio runtime: it keeps its handle to run loads on the
    /// blocking pool.
    #[must_use]
    pub fn new(fetcher: Arc<dyn ImageFetchPort>) -> Self {
        Self {
            inner: Arc::new(Inner {
                cache: Mutex::new(Cache::default()),
                fetcher,
                settled: watch::channel(0).0,
                runtime: tokio::runtime::Handle::current(),
            }),
            shelf: PictureShelf::default(),
        }
    }

    /// This store also answering for the pictures `shelf` holds, which it never loads.
    #[must_use]
    pub fn with_shelf(mut self, pictures: PictureShelf) -> Self {
        self.shelf = pictures;
        self
    }

    /// Drops what the store has for `src`, so the next lookup reads it again.
    pub fn forget(&self, src: &ImageSrc) {
        if let Some(mut cache) = self.inner.cache() {
            cache.forget(src);
        }
    }
}

impl std::fmt::Debug for LoadingImageStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cached = self.inner.cache().map(|cache| cache.len());
        formatter
            .debug_struct("LoadingImageStore")
            .field("cached", &cached)
            .finish_non_exhaustive()
    }
}

impl Inner {
    /// The cache, or `None` when a panic poisoned its lock.
    fn cache(&self) -> Option<MutexGuard<'_, Cache>> {
        self.cache.lock().ok()
    }

    /// Reads, decodes and caches `src`, then tells the listeners.
    fn load(&self, src: &ImageSrc) {
        let outcome = self
            .read(src)
            .inspect_err(|error| log_load_failed(src, error));
        if let Some(mut cache) = self.cache() {
            match outcome {
                Ok(picture) => cache.settle(src, picture),
                Err(_) => cache.fail(src, Instant::now()),
            }
        }
        self.settled
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    fn read(&self, src: &ImageSrc) -> Result<Picture, ImageError> {
        let bytes = self.fetcher.fetch(&src.location()?)?;
        decode(&bytes)
    }
}

/// Logs at warn that `src` could not be loaded and why. Out of line to keep its caller under
/// `cognitive_complexity`.
fn log_load_failed(src: &ImageSrc, error: &ImageError) {
    tracing::warn!(target: "cranky::images", src = src.as_str(), %error, "image load failed");
}

impl ImageStorePort for LoadingImageStore {
    fn lookup(&self, src: &ImageSrc) -> Lookup {
        if let Some(held) = self.shelf.find(src) {
            return held;
        }
        let Some(mut cache) = self.inner.cache() else {
            return Lookup::Failed;
        };
        if let Some(found) = cache.lookup(src, Instant::now()) {
            return found;
        }
        cache.start(src);
        drop(cache);
        let inner = Arc::clone(&self.inner);
        let owned = src.clone();
        self.inner
            .runtime
            .spawn_blocking(move || inner.load(&owned));
        Lookup::Pending
    }

    fn status(&self, src: &ImageSrc) -> Status {
        if let Some(held) = self.shelf.find(src) {
            return match held {
                Lookup::Ready(_) => Status::Ready,
                _ => Status::Failed,
            };
        }
        self.inner
            .cache()
            .map_or(Status::Failed, |cache| cache.status(src, Instant::now()))
    }

    fn settled(&self) -> watch::Receiver<u64> {
        self.inner.settled.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::source::Location;
    use cranky_test_utils::{block_on, capture_logs};
    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeFetcher {
        calls: AtomicUsize,
        bytes: Option<Vec<u8>>,
    }

    impl FakeFetcher {
        fn new(bytes: Option<Vec<u8>>) -> Arc<Self> {
            Arc::new(Self {
                calls: AtomicUsize::new(0),
                bytes,
            })
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl ImageFetchPort for FakeFetcher {
        fn fetch(&self, _location: &Location) -> Result<Vec<u8>, ImageError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.bytes.clone().ok_or(ImageError::TooLarge { limit: 1 })
        }
    }

    fn png() -> Vec<u8> {
        let image = RgbaImage::from_pixel(2, 2, Rgba([1, 2, 3, 255]));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn src() -> ImageSrc {
        ImageSrc::new("/a.png")
    }

    #[test]
    fn a_source_loads_once_and_is_then_ready() {
        block_on(async {
            let fetcher = FakeFetcher::new(Some(png()));
            let store = LoadingImageStore::new(fetcher.clone());
            let mut settled = store.settled();
            assert_eq!(store.lookup(&src()), Lookup::Pending);
            assert_eq!(store.lookup(&src()), Lookup::Pending);
            settled.changed().await.unwrap();
            assert!(matches!(store.lookup(&src()), Lookup::Ready(_)));
            assert!(matches!(store.lookup(&src()), Lookup::Ready(_)));
            assert_eq!(fetcher.calls(), 1);
            assert_eq!(store.status(&src()), Status::Ready);
        });
    }

    #[test]
    fn a_forgotten_source_is_read_again() {
        block_on(async {
            let fetcher = FakeFetcher::new(Some(png()));
            let store = LoadingImageStore::new(fetcher.clone());
            let mut settled = store.settled();
            store.lookup(&src());
            settled.changed().await.unwrap();

            store.forget(&src());

            assert_eq!(store.status(&src()), Status::Absent);
            assert_eq!(store.lookup(&src()), Lookup::Pending);
            settled.changed().await.unwrap();
            assert_eq!(fetcher.calls(), 2);
        });
    }

    #[test]
    fn a_failed_load_warns_once_and_is_not_retried_at_once() {
        let fetcher = FakeFetcher::new(None);
        let store = block_on(async { LoadingImageStore::new(fetcher.clone()) });
        // The log capture follows the thread, so the load runs on this one.
        let logs = capture_logs(|| store.inner.load(&src()));
        assert_eq!(logs.matches("image load failed").count(), 1, "{logs}");
        assert_eq!(store.status(&src()), Status::Failed);
        assert_eq!(store.lookup(&src()), Lookup::Failed);
        assert_eq!(fetcher.calls(), 1);
    }

    #[test]
    fn a_held_picture_is_ready_at_once_and_fails_once_let_go() {
        let fetcher = FakeFetcher::new(None);
        let shelf = PictureShelf::default();
        let store = block_on(async { LoadingImageStore::new(fetcher.clone()) });
        let store = store.with_shelf(shelf.clone());
        let picture = Picture::new(
            cranky_primitives::BinaryData::new(vec![1, 2, 3, 4]),
            cranky_primitives::Size::new(1, 1),
        );
        let held = shelf.hold(picture);
        let src = held.src().clone();
        assert!(matches!(store.lookup(&src), Lookup::Ready(_)));
        assert_eq!(store.status(&src), Status::Ready);
        drop(held);
        assert_eq!(store.lookup(&src), Lookup::Failed);
        assert_eq!(store.status(&src), Status::Failed);
        assert_eq!(fetcher.calls(), 0);
    }

    #[test]
    fn an_unsupported_source_fails_without_fetching() {
        let fetcher = FakeFetcher::new(Some(png()));
        let store = block_on(async { LoadingImageStore::new(fetcher.clone()) });
        let src = ImageSrc::new("cover.png");
        let logs = capture_logs(|| store.inner.load(&src));
        assert!(logs.contains("unsupported image source"), "{logs}");
        assert_eq!(store.status(&src), Status::Failed);
        assert_eq!(fetcher.calls(), 0);
    }
}
