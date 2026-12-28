//! The limits a picture is loaded and kept under, and the handle they are shared through.

use std::sync::{Arc, LazyLock, PoisonError, RwLock};

/// The longest side, in pixels, a picture keeps unless the user sets another.
const DEFAULT_MAX_SIDE: u32 = 512;
/// The largest source, in bytes, that is read unless the user sets another: 16 MiB.
const DEFAULT_MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
/// How many `ui.image` sources are kept unless the user sets another number.
const DEFAULT_CACHE_ENTRIES: usize = 32;

/// The longest side any setting allows.
pub(crate) const SIDE_CEILING: u32 = 2048;
/// The largest source any setting allows: 64 MiB.
pub(crate) const SOURCE_CEILING: u64 = 64 * 1024 * 1024;

/// How large a picture may be and how many `ui.image` sources are kept.
///
/// The bounds a user may set are checked where the configuration is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageLimits {
    max_side: u32,
    max_source_bytes: u64,
    cache_entries: usize,
}

impl ImageLimits {
    /// Pictures of at most `max_side` pixels on their longer side, read from at most
    /// `max_source_bytes`, `cache_entries` of them kept.
    #[must_use]
    pub const fn new(max_side: u32, max_source_bytes: u64, cache_entries: usize) -> Self {
        Self {
            max_side,
            max_source_bytes,
            cache_entries,
        }
    }

    /// The longest side, in pixels, a decoded picture keeps.
    #[must_use]
    pub const fn max_side(self) -> u32 {
        self.max_side
    }

    /// The largest source, in bytes, that is read.
    #[must_use]
    pub const fn max_source_bytes(self) -> u64 {
        self.max_source_bytes
    }

    /// How many `ui.image` sources are kept.
    #[must_use]
    pub const fn cache_entries(self) -> usize {
        self.cache_entries
    }
}

impl Default for ImageLimits {
    fn default() -> Self {
        Self::new(
            DEFAULT_MAX_SIDE,
            DEFAULT_MAX_SOURCE_BYTES,
            DEFAULT_CACHE_ENTRIES,
        )
    }
}

/// The limits in force, read by every loader at the time it loads. Clones share them.
#[derive(Debug, Clone, Default)]
pub struct SharedLimits(Arc<RwLock<ImageLimits>>);

impl SharedLimits {
    /// The limits of this process, which every loader follows unless it is given others.
    #[must_use]
    pub fn process() -> Self {
        static PROCESS: LazyLock<SharedLimits> = LazyLock::new(SharedLimits::default);
        PROCESS.clone()
    }

    /// The limits in force now.
    #[must_use]
    pub fn get(&self) -> ImageLimits {
        // A poisoned lock still holds a whole value: it is only ever replaced.
        *self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts `limits` in force for every load that starts from now on.
    pub fn set(&self, limits: ImageLimits) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = limits;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_512_px_16_mib_and_32_entries() {
        let limits = ImageLimits::default();
        assert_eq!(limits.max_side(), 512);
        assert_eq!(limits.max_source_bytes(), 16 * 1024 * 1024);
        assert_eq!(limits.cache_entries(), 32);
    }

    #[test]
    fn a_clone_sees_what_was_set() {
        let limits = SharedLimits::default();
        let seen = limits.clone();
        limits.set(ImageLimits::new(128, 1, 8));
        assert_eq!(seen.get(), ImageLimits::new(128, 1, 8));
    }
}
