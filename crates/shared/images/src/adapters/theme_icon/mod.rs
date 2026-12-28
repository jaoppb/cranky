//! Finds an icon by name or path, decodes it within the crate's limits and caches it.

use super::decode::decode_to_side;
use super::fetch_file::read_file;
use crate::domain::icon_cache::{CachedIcon, IconCache};
use crate::domain::picture::Picture;
use crate::domain::theme_icon::IconRequest;
use freedesktop_icons::lookup;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Loads theme icons on the blocking pool and remembers the most recently used ones, lookups
/// that found nothing included. Clones share the cache.
#[derive(Clone, Default)]
pub struct ThemeIconLoader {
    cache: Arc<Mutex<IconCache>>,
}

impl ThemeIconLoader {
    /// A loader with an empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The icon `request` names, its longer side [`IconRequest::size`] pixels long and its
    /// proportions kept, or `None` when there is none that can be loaded.
    ///
    /// The name is an absolute path to a regular file, or else a plain name, searched in the
    /// theme directory and then in the icon themes; any other name with a `/` or `..` is
    /// refused. Must be awaited inside the Tokio runtime.
    pub async fn load(&self, request: IconRequest) -> Option<Arc<Picture>> {
        if let Some(cached) = self.cached(&request) {
            return cached.into_icon();
        }
        let wanted = request.clone();
        let icon = tokio::task::spawn_blocking(move || read_icon(&wanted))
            .await
            .ok()
            .flatten();
        self.remember(request, icon.clone());
        icon
    }

    /// [`load`](Self::load) on the calling thread, which it blocks: for a caller that has a
    /// thread of its own to wait on a slow disk.
    #[must_use]
    pub fn load_blocking(&self, request: IconRequest) -> Option<Arc<Picture>> {
        if let Some(cached) = self.cached(&request) {
            return cached.into_icon();
        }
        let icon = read_icon(&request);
        self.remember(request, icon.clone());
        icon
    }

    fn cached(&self, request: &IconRequest) -> Option<CachedIcon> {
        self.cache.lock().ok()?.get(request)
    }

    fn remember(&self, request: IconRequest, icon: Option<Arc<Picture>>) {
        if let Ok(mut cache) = self.cache.lock() {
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
fn read_icon(request: &IconRequest) -> Option<Arc<Picture>> {
    let bytes = read_file(&find_icon(request)?).ok()?;
    let picture = decode_to_side(&bytes, request.size().pixels()).ok()?;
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
