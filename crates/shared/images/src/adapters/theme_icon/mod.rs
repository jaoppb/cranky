//! Finds an icon by name or path, decodes it within the crate's limits and caches it.

use super::decode::decode_to_side;
use super::fetch_file::read_file;
use crate::domain::icon_cache::{CachedIcon, IconCache};
use crate::domain::limits::{ImageLimits, SharedLimits};
use crate::domain::picture::Picture;
use crate::domain::theme_icon::IconRequest;
use freedesktop_icons::lookup;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Loads theme icons on the blocking pool and remembers the most recently used ones, lookups
/// that found nothing included. Clones share the cache.
#[derive(Clone)]
pub struct ThemeIconLoader {
    cache: Arc<Mutex<IconCache>>,
    limits: SharedLimits,
}

impl Default for ThemeIconLoader {
    fn default() -> Self {
        Self::following(SharedLimits::process())
    }
}

impl ThemeIconLoader {
    /// A loader with an empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A loader with an empty cache that loads under `limits`, whatever they are at each load.
    #[must_use]
    pub fn following(limits: SharedLimits) -> Self {
        Self {
            cache: Arc::default(),
            limits,
        }
    }

    /// The icon `request` names, its longer side [`IconRequest::size`] pixels long and its
    /// proportions kept, or `None` when there is none that can be loaded.
    ///
    /// The name is an absolute path to a regular file, or else a plain name, searched in the
    /// theme directory and then in the icon themes; any other name with a `/` or `..` is
    /// refused. Must be awaited inside the Tokio runtime.
    pub async fn load(&self, request: IconRequest) -> Option<Arc<Picture>> {
        let limits = self.limits.get();
        if let Some(cached) = self.cached(&request, limits) {
            return cached.into_icon();
        }
        let wanted = request.clone();
        let icon = tokio::task::spawn_blocking(move || read_icon(&wanted, limits))
            .await
            .ok()
            .flatten();
        self.remember(request, (icon.clone(), limits));
        icon
    }

    /// [`load`](Self::load) on the calling thread, which it blocks: for a caller that has a
    /// thread of its own to wait on a slow disk.
    #[must_use]
    pub fn load_blocking(&self, request: IconRequest) -> Option<Arc<Picture>> {
        let limits = self.limits.get();
        if let Some(cached) = self.cached(&request, limits) {
            return cached.into_icon();
        }
        let icon = read_icon(&request, limits);
        self.remember(request, (icon.clone(), limits));
        icon
    }

    fn cached(&self, request: &IconRequest, limits: ImageLimits) -> Option<CachedIcon> {
        let mut cache = self.cache.lock().ok()?;
        cache.follow(limits);
        cache.get(request)
    }

    /// Caches `icon`, unless the limits changed while it loaded.
    fn remember(&self, request: IconRequest, (icon, limits): (Option<Arc<Picture>>, ImageLimits)) {
        if limits == self.limits.get()
            && let Ok(mut cache) = self.cache.lock()
        {
            cache.insert(request, CachedIcon::from(icon));
        }
    }
}

impl std::fmt::Debug for ThemeIconLoader {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cached = self.cache.lock().ok().map(|cache| cache.len());
        formatter
            .debug_struct("ThemeIconLoader")
            .field("cached", &cached)
            .finish_non_exhaustive()
    }
}

/// Finds and decodes the icon; blocking, as it reads the disk.
fn read_icon(request: &IconRequest, limits: ImageLimits) -> Option<Arc<Picture>> {
    let bytes = read_file(&find_icon(request)?, limits.max_source_bytes()).ok()?;
    let side = request.size().pixels().min(limits.max_side());
    let picture = decode_to_side(&bytes, side).ok()?;
    Some(Arc::new(picture))
}

/// The regular file of the icon: anything else, a FIFO or a device, is never opened.
fn find_icon(request: &IconRequest) -> Option<PathBuf> {
    let name = request.name();
    let path = Path::new(name);
    let found = if path.is_absolute() {
        Some(path.to_path_buf())
    } else if is_plain_name(name) {
        request
            .theme_dir()
            .and_then(|directory| find_in_directory(name, directory))
            .or_else(|| lookup(name).with_size(request.size().logical()).find())
    } else {
        None
    };
    found.filter(|file| file.is_file())
}

/// Whether `name` cannot leave the directory it is joined to.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && !name.contains("..")
}

/// `name.png` in `directory`, else `name.svg` there, when either is a file.
fn find_in_directory(name: &str, directory: &Path) -> Option<PathBuf> {
    ["png", "svg"]
        .iter()
        .map(|extension| directory.join(format!("{name}.{extension}")))
        .find(|file| file.is_file())
}

#[cfg(test)]
mod tests;
