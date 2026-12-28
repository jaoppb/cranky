use super::decode::decode;
use crate::domain::cache::Cache;
use crate::domain::errors::ImageError;
use crate::domain::limits::{ImageLimits, SharedLimits};
use crate::domain::picture::{Lookup, Picture, Status};
use crate::domain::shelf::PictureShelf;
use crate::domain::source::ImageSrc;
use crate::ports::{ImageFetchPort, ImageStorePort, SourceHold};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tokio::sync::watch;

struct Inner {
    cache: Mutex<Cache>,
    limits: SharedLimits,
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
        Self::following(fetcher, SharedLimits::process())
    }

    /// A store that reads through `fetcher` under `limits`, whatever they are at each load.
    ///
    /// Must be called inside the Tokio runtime, as [`LoadingImageStore::new`].
    #[must_use]
    pub fn following(fetcher: Arc<dyn ImageFetchPort>, limits: SharedLimits) -> Self {
        Self {
            inner: Arc::new(Inner {
                cache: Mutex::new(Cache::default()),
                limits,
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
    /// The cache under the limits in force, or `None` when a panic poisoned its lock.
    fn cache(&self) -> Option<MutexGuard<'_, Cache>> {
        let mut cache = self.cache.lock().ok()?;
        cache.follow(self.limits.get());
        Some(cache)
    }

    fn release(&self, sources: &[ImageSrc]) {
        if let Some(mut cache) = self.cache() {
            cache.release(sources);
        }
    }

    /// Reads, decodes and caches `src` under the limits its load started with, then tells the
    /// listeners. What it read is dropped when the limits have changed since.
    fn load(&self, src: &ImageSrc, (limits, generation): (ImageLimits, u64)) {
        let outcome = self
            .read(src, limits)
            .inspect_err(|error| log_load_failed(src, error));
        if let Some(mut cache) = self.cache()
            && cache.limits().1 == generation
        {
            match outcome {
                Ok(picture) => cache.settle(src, picture),
                Err(_) => cache.fail(src, Instant::now()),
            }
        }
        self.settled
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    fn read(&self, src: &ImageSrc, limits: ImageLimits) -> Result<Picture, ImageError> {
        let location = src.location()?;
        let bytes = self.fetcher.fetch(&location, limits.max_source_bytes())?;
        decode(&bytes, limits.max_side())
    }
}

/// Logs at warn that more `ui.image` sources are shown than `[images] cache_entries` keeps. Out
/// of line to keep its caller under `cognitive_complexity`.
fn log_over_capacity(limits: ImageLimits) {
    tracing::warn!(
        target: "cranky::images",
        cache_entries = limits.cache_entries(),
        "more images are shown than cache_entries keeps; all of them are kept"
    );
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
        let started = cache.limits();
        drop(cache);
        let inner = Arc::clone(&self.inner);
        let owned = src.clone();
        self.inner
            .runtime
            .spawn_blocking(move || inner.load(&owned, started));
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

    fn hold(&self, sources: Vec<ImageSrc>) -> SourceHold {
        // The shelf's pictures are not in the cache, so they take none of its room.
        let cached: Vec<ImageSrc> = sources
            .into_iter()
            .filter(|src| self.shelf.find(src).is_none())
            .collect();
        let Some(mut cache) = self.inner.cache() else {
            return SourceHold::default();
        };
        if cache.hold(&cached) {
            log_over_capacity(cache.limits().0);
        }
        drop(cache);
        let inner = Arc::clone(&self.inner);
        SourceHold::new(move || inner.release(&cached))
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
        fn fetch(&self, _location: &Location, _max_bytes: u64) -> Result<Vec<u8>, ImageError> {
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
        let logs = capture_logs(|| store.inner.load(&src(), Default::default()));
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

    fn following(limits: &SharedLimits) -> (LoadingImageStore, Arc<FakeFetcher>) {
        let fetcher = FakeFetcher::new(Some(png()));
        let store = LoadingImageStore::following(fetcher.clone(), limits.clone());
        (store, fetcher)
    }

    async fn loaded_side(store: &LoadingImageStore) -> u32 {
        let mut settled = store.settled();
        assert_eq!(store.lookup(&src()), Lookup::Pending);
        settled.changed().await.unwrap();
        let Lookup::Ready(picture) = store.lookup(&src()) else {
            panic!("not ready");
        };
        picture.size().width()
    }

    #[test]
    fn a_change_of_the_limits_reads_a_picture_again_at_the_new_side() {
        let limits = SharedLimits::default();
        block_on(async {
            let (store, fetcher) = following(&limits);
            assert_eq!(loaded_side(&store).await, 2);

            limits.set(ImageLimits::new(1, 1024, 8));

            assert_eq!(store.status(&src()), Status::Absent);
            assert_eq!(loaded_side(&store).await, 1);
            assert_eq!(fetcher.calls(), 2);
        });
    }

    #[test]
    fn a_load_that_ends_after_the_limits_changed_is_dropped() {
        let limits = SharedLimits::default();
        let fetcher = FakeFetcher::new(Some(png()));
        let store = block_on(async { LoadingImageStore::following(fetcher, limits.clone()) });
        let started = store.inner.cache().unwrap().limits();
        limits.set(ImageLimits::new(1, 1024, 8));

        store.inner.load(&src(), started);

        assert_eq!(store.status(&src()), Status::Absent);
    }

    fn load_all(store: &LoadingImageStore, sources: &[ImageSrc]) {
        let started = store.inner.cache().unwrap().limits();
        for src in sources {
            store.inner.load(src, started);
        }
    }

    fn ready_of(store: &LoadingImageStore, sources: &[ImageSrc]) -> usize {
        let ready = |src: &&ImageSrc| store.status(src) == Status::Ready;
        sources.iter().filter(ready).count()
    }

    #[test]
    fn held_sources_outnumbering_the_entries_warn_once_and_stay() {
        let limits = SharedLimits::default();
        limits.set(ImageLimits::new(512, 1024, 1));
        let (store, _fetcher) = block_on(async { following(&limits) });
        let sources = [ImageSrc::new("/a.png"), ImageSrc::new("/b.png")];
        let hold = || store.hold(sources.to_vec());
        let mut holds = None;
        let logs = capture_logs(|| holds = Some((hold(), hold())));
        load_all(&store, &sources);
        assert_eq!(logs.matches("cache_entries keeps").count(), 1, "{logs}");
        assert_eq!(ready_of(&store, &sources), 2);

        drop(holds);

        assert_eq!(ready_of(&store, &sources), 1);
    }

    #[test]
    fn an_unsupported_source_fails_without_fetching() {
        let fetcher = FakeFetcher::new(Some(png()));
        let store = block_on(async { LoadingImageStore::new(fetcher.clone()) });
        let src = ImageSrc::new("cover.png");
        let logs = capture_logs(|| store.inner.load(&src, Default::default()));
        assert!(logs.contains("unsupported image source"), "{logs}");
        assert_eq!(store.status(&src), Status::Failed);
        assert_eq!(fetcher.calls(), 0);
    }
}
