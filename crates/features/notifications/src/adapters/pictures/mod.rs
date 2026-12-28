//! Loads the pictures a notification names, on threads of their own and within a time, so
//! neither a slow disk nor a hostile file holds up the service for long.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use cranky_images::adapters::{ThemeIconLoader, picture_of_file, picture_of_pixels};
use cranky_images::domain::picture::Picture;
use cranky_images::domain::raw::RawPixels;
use cranky_images::domain::shelf::{HeldPicture, PictureShelf};
use cranky_images::domain::theme_icon::{IconRequest, IconSize};
use tokio::sync::oneshot;

use crate::domain::pictures::Pictures;

/// The longer side a held picture has at most: the size it is drawn at, at scale 2.
const SIDE: u32 = 128;

/// The size theme icons are looked up at, drawn at scale 2.
const LOOKUP: u16 = 64;

/// How long a picture may take to load before its notification goes without it.
const DEADLINE: Duration = Duration::from_millis(500);

/// How many loads from the disk may run at once, the given-up ones included: a path that never
/// answers takes a thread for good, and apps can name it again and again.
const DISK_LOADS: usize = 4;

/// Where one picture may come from.
#[derive(Debug)]
pub(super) enum Source {
    /// Pixels the app sent.
    Pixels(RawPixels),
    /// A file it named.
    File(PathBuf),
    /// An icon of the themes it named.
    Name(String),
}

/// Where the pictures of one notification may come from, the first that loads winning.
#[derive(Default)]
pub(super) struct Sources {
    pub(super) image: Vec<Source>,
    pub(super) icon: Vec<Source>,
}

type Read = Arc<dyn Fn(&Source) -> Option<Picture> + Send + Sync>;

/// Loads pictures into a shelf. Clones share the shelf and the limit on loads.
#[derive(Clone)]
pub(super) struct PictureLoader {
    shelf: PictureShelf,
    read: Read,
    busy: Arc<AtomicUsize>,
}

impl PictureLoader {
    pub(super) fn new(shelf: PictureShelf) -> Self {
        let icons = ThemeIconLoader::new();
        Self::reading(shelf, Arc::new(move |source| read(&icons, source)))
    }

    fn reading(shelf: PictureShelf, read: Read) -> Self {
        Self {
            shelf,
            read,
            busy: Arc::default(),
        }
    }

    /// The pictures of `sources`, each given up after [`DEADLINE`].
    pub(super) async fn load(&self, sources: Sources) -> Pictures {
        let (image, icon) = tokio::join!(self.first(sources.image), self.first(sources.icon));
        Pictures::new(image, icon)
    }

    /// The first of `sources` that loads, held.
    async fn first(&self, mut sources: Vec<Source>) -> Option<HeldPicture> {
        if sources.is_empty() {
            return None;
        }
        let slot = Slot::take(&self.busy);
        if slot.is_none() {
            // Only what cannot get stuck is still read.
            sources.retain(|source| matches!(source, Source::Pixels(_)));
        }
        let (loaded, waiting) = oneshot::channel();
        let read = Arc::clone(&self.read);
        let spawned = std::thread::Builder::new()
            .name("cranky-picture".to_owned())
            .spawn(move || {
                let picture = sources.iter().find_map(|source| read(source));
                drop(slot);
                let _ = loaded.send(picture);
            });
        spawned.ok()?;
        let picture = tokio::time::timeout(DEADLINE, waiting).await.ok()?.ok()??;
        Some(self.shelf.hold(picture))
    }
}

impl std::fmt::Debug for PictureLoader {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PictureLoader")
            .field("shelf", &self.shelf)
            .field("busy", &self.busy)
            .finish_non_exhaustive()
    }
}

/// One of the [`DISK_LOADS`], free again when dropped.
struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn take(busy: &Arc<AtomicUsize>) -> Option<Self> {
        let more = |taken: usize| (taken < DISK_LOADS).then(|| taken.saturating_add(1));
        busy.try_update(Ordering::SeqCst, Ordering::SeqCst, more)
            .ok()?;
        Some(Self(Arc::clone(busy)))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Reads one source; blocking. What fails is logged without its path or name, which are the
/// notification's.
fn read(icons: &ThemeIconLoader, source: &Source) -> Option<Picture> {
    let found = match source {
        Source::Pixels(pixels) => picture_of_pixels(pixels, SIDE).ok(),
        Source::File(path) => picture_of_file(path, SIDE).ok(),
        Source::Name(name) => themed(icons, name),
    };
    if found.is_none() {
        log_refused();
    }
    found
}

fn themed(icons: &ThemeIconLoader, name: &str) -> Option<Picture> {
    let request = IconRequest::new(name, None, IconSize::new(LOOKUP, 2.0));
    icons.load_blocking(request).map(Arc::unwrap_or_clone)
}

/// Logs that a picture of a notification was refused or not found.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_refused() {
    tracing::debug!("A picture of a notification could not be loaded");
}

#[cfg(test)]
mod tests;
