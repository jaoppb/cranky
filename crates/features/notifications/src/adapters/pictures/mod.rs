//! Loads the pictures a notification names, on threads of their own and within a time, so
//! neither a slow disk nor a hostile file holds up the service for long.
mod workers;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cranky_images::adapters::{ThemeIconLoader, picture_of_file, picture_of_pixels};
use cranky_images::domain::picture::Picture;
use cranky_images::domain::raw::RawPixels;
use cranky_images::domain::shelf::{HeldPicture, PictureShelf};
use cranky_images::domain::theme_icon::{IconRequest, IconSize};
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::domain::pictures::Pictures;
use workers::{Worker, Workers};

/// The longer side a held picture has at most: the size it is drawn at, at scale 2.
const SIDE: u32 = 128;

/// The size theme icons are looked up at, drawn at scale 2.
const LOOKUP: u16 = 64;

/// How long a picture may take to load before its notification goes without it.
const DEADLINE: Duration = Duration::from_millis(500);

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

/// Loads pictures into a shelf. Clones share the shelf and the threads that read.
#[derive(Clone)]
pub(super) struct PictureLoader {
    shelf: PictureShelf,
    read: Read,
    workers: Workers,
}

impl PictureLoader {
    pub(super) fn new(shelf: PictureShelf) -> Self {
        let icons = ThemeIconLoader::new();
        Self::reading(shelf, Arc::new(move |source| read(&icons, source)))
    }

    fn reading(shelf: PictureShelf, read: Read) -> Self {
        Self {
            shelf,
            workers: Workers::default(),
            read,
        }
    }

    /// The pictures of `sources`, those not loaded within [`DEADLINE`] left out.
    pub(super) async fn load(&self, sources: Sources) -> Pictures {
        let deadline = Instant::now().checked_add(DEADLINE);
        let image = self.first(sources.image, deadline).await;
        let icon = self.first(sources.icon, deadline).await;
        Pictures::new(image, icon)
    }

    /// The first of `sources` that loads before `deadline`, held.
    async fn first(&self, sources: Vec<Source>, deadline: Option<Instant>) -> Option<HeldPicture> {
        if sources.is_empty() {
            return None;
        }
        let picture = match self.workers.free() {
            Some(worker) => self.on(worker, sources, deadline?).await?,
            None => self.in_memory(sources)?,
        };
        Some(self.shelf.hold(picture))
    }

    /// Reads `sources` on `worker`, which is given up at `deadline`.
    async fn on(&self, worker: Worker, sources: Vec<Source>, deadline: Instant) -> Option<Picture> {
        let (loaded, waiting) = oneshot::channel();
        worker.run(sources, (Arc::clone(&self.read), loaded))?;
        tokio::time::timeout_at(deadline, waiting)
            .await
            .ok()?
            .ok()?
    }

    /// With every thread stuck, only what cannot get stuck is still read.
    fn in_memory(&self, mut sources: Vec<Source>) -> Option<Picture> {
        sources.retain(|source| matches!(source, Source::Pixels(_)));
        sources.iter().find_map(|source| (self.read)(source))
    }
}

impl std::fmt::Debug for PictureLoader {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PictureLoader")
            .field("shelf", &self.shelf)
            .field("workers", &self.workers)
            .finish_non_exhaustive()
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
