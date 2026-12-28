//! The bounded cache of theme icons, lookups that found nothing included.

use super::limits::ImageLimits;
use super::picture::Picture;
use super::theme_icon::IconRequest;
use std::collections::HashMap;
use std::sync::Arc;

/// How many requests the cache keeps.
pub(crate) const CAPACITY: usize = 128;

/// What a lookup found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CachedIcon {
    Found(Arc<Picture>),
    /// Nothing loadable; not looked up again while cached.
    Missing,
}

impl CachedIcon {
    pub(crate) fn into_icon(self) -> Option<Arc<Picture>> {
        match self {
            Self::Found(picture) => Some(picture),
            Self::Missing => None,
        }
    }
}

impl From<Option<Arc<Picture>>> for CachedIcon {
    fn from(icon: Option<Arc<Picture>>) -> Self {
        icon.map_or(Self::Missing, Self::Found)
    }
}

#[derive(Debug)]
struct Entry {
    icon: CachedIcon,
    used: u64,
}

/// The [`CAPACITY`] most recently used requests and their icons.
#[derive(Debug, Default)]
pub(crate) struct IconCache {
    entries: HashMap<IconRequest, Entry>,
    counter: u64,
    /// The limits the icons were loaded under.
    limits: ImageLimits,
}

impl IconCache {
    /// Drops every icon when `limits` are not those they were loaded under.
    pub(crate) fn follow(&mut self, limits: ImageLimits) {
        if limits != self.limits {
            self.limits = limits;
            self.entries.clear();
        }
    }

    /// What is cached for `request`, marking it used.
    pub(crate) fn get(&mut self, request: &IconRequest) -> Option<CachedIcon> {
        let used = self.next_use();
        let entry = self.entries.get_mut(request)?;
        entry.used = used;
        Some(entry.icon.clone())
    }

    /// Caches `icon` for `request`, dropping the least recently used one when full.
    pub(crate) fn insert(&mut self, request: IconRequest, icon: CachedIcon) {
        let used = self.next_use();
        self.entries.insert(request, Entry { icon, used });
        while self.entries.len() > CAPACITY && self.evict_oldest() {}
    }

    /// How many requests are cached.
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    const fn next_use(&mut self) -> u64 {
        self.counter = self.counter.wrapping_add(1);
        self.counter
    }

    /// Drops the least recently used request; whether there was one.
    fn evict_oldest(&mut self) -> bool {
        let oldest = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.used)
            .map(|(request, _)| request.clone());
        oldest.is_some_and(|request| self.entries.remove(&request).is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::theme_icon::IconSize;

    fn request(index: usize) -> IconRequest {
        IconRequest::new(index.to_string(), None, IconSize::new(24, 1.0))
    }

    #[test]
    fn a_full_cache_drops_the_least_recently_used_request() {
        let mut cache = IconCache::default();
        for index in 0..CAPACITY {
            cache.insert(request(index), CachedIcon::Missing);
        }
        assert!(cache.get(&request(0)).is_some());

        cache.insert(request(CAPACITY), CachedIcon::Missing);

        assert_eq!(cache.len(), CAPACITY);
        assert_eq!(cache.get(&request(1)), None);
        assert_eq!(cache.get(&request(0)), Some(CachedIcon::Missing));
        assert_eq!(cache.get(&request(CAPACITY)), Some(CachedIcon::Missing));
    }

    #[test]
    fn the_size_and_the_theme_directory_are_part_of_the_key() {
        let mut cache = IconCache::default();
        let size = IconSize::new(24, 1.0);
        cache.insert(IconRequest::new("a", None, size), CachedIcon::Missing);
        let larger = IconRequest::new("a", None, IconSize::new(24, 2.0));
        let themed = IconRequest::new("a", Some("/theme".into()), size);
        assert_eq!(cache.get(&larger), None);
        assert_eq!(cache.get(&themed), None);
    }
}
