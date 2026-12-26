//! The cache of decoded pictures and its limits.

use super::picture::{Lookup, Picture, Status};
use super::source::ImageSrc;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The largest source, in bytes, that is read: 16 MiB.
pub const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
/// The longest side, in pixels, a decoded picture keeps.
pub const MAX_SIDE: u32 = 512;
/// How many sources the cache keeps.
pub(crate) const CAPACITY: usize = 32;
/// How long a failed source is left alone before it is tried again.
pub(crate) const RETRY_AFTER: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
enum State {
    Pending,
    Ready(Arc<Picture>),
    Failed { since: Instant },
}

#[derive(Debug, Clone)]
struct Entry {
    state: State,
    used: u64,
}

/// The most recently used sources and what became of them; it keeps no clock, every method that
/// needs the time takes it.
#[derive(Debug, Default)]
pub(crate) struct Cache {
    entries: HashMap<ImageSrc, Entry>,
    counter: u64,
}

impl Cache {
    /// What the cache has for `src` at `now`, changing nothing.
    pub(crate) fn status(&self, src: &ImageSrc, now: Instant) -> Status {
        match self.entries.get(src).map(|entry| &entry.state) {
            None => Status::Absent,
            Some(State::Pending) => Status::Pending,
            Some(State::Ready(_)) => Status::Ready,
            Some(State::Failed { since }) if expired(*since, now) => Status::Absent,
            Some(State::Failed { .. }) => Status::Failed,
        }
    }

    /// What the cache has for `src`, marking it used; `None` when it has nothing (an expired
    /// failure is forgotten).
    pub(crate) fn lookup(&mut self, src: &ImageSrc, now: Instant) -> Option<Lookup> {
        if self.status(src, now) == Status::Absent {
            self.entries.remove(src);
            return None;
        }
        let used = self.next_use();
        let entry = self.entries.get_mut(src)?;
        entry.used = used;
        Some(match &entry.state {
            State::Pending => Lookup::Pending,
            State::Ready(picture) => Lookup::Ready(Arc::clone(picture)),
            State::Failed { .. } => Lookup::Failed,
        })
    }

    /// Records that `src` is loading.
    pub(crate) fn start(&mut self, src: &ImageSrc) {
        self.insert(src, State::Pending);
    }

    /// Records that the load of `src` ended with `picture`.
    pub(crate) fn settle(&mut self, src: &ImageSrc, picture: Picture) {
        self.insert(src, State::Ready(Arc::new(picture)));
    }

    /// Records that the load of `src` failed at `now`.
    pub(crate) fn fail(&mut self, src: &ImageSrc, now: Instant) {
        self.insert(src, State::Failed { since: now });
    }

    /// Drops `src`, whatever became of it.
    pub(crate) fn forget(&mut self, src: &ImageSrc) {
        self.entries.remove(src);
    }

    /// How many sources the cache holds.
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    fn insert(&mut self, src: &ImageSrc, state: State) {
        let used = self.next_use();
        self.entries.insert(src.clone(), Entry { state, used });
        while self.entries.len() > CAPACITY && self.evict_oldest() {}
    }

    const fn next_use(&mut self) -> u64 {
        self.counter = self.counter.wrapping_add(1);
        self.counter
    }

    /// Drops the least recently used source that is not loading; whether there was one.
    fn evict_oldest(&mut self) -> bool {
        let oldest = self
            .entries
            .iter()
            .filter(|(_, entry)| !matches!(entry.state, State::Pending))
            .min_by_key(|(_, entry)| entry.used)
            .map(|(src, _)| src.clone());
        oldest.is_some_and(|src| self.entries.remove(&src).is_some())
    }
}

fn expired(failed_at: Instant, now: Instant) -> bool {
    now.saturating_duration_since(failed_at) >= RETRY_AFTER
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_primitives::{BinaryData, Size};

    fn src(name: &str) -> ImageSrc {
        ImageSrc::new(format!("/{name}.png"))
    }

    fn picture() -> Picture {
        Picture::new(BinaryData::new(vec![1, 2, 3, 4]), Size::new(1, 1))
    }

    fn ready(cache: &mut Cache, name: &str) {
        cache.start(&src(name));
        cache.settle(&src(name), picture());
    }

    #[test]
    fn an_unknown_source_is_absent() {
        let mut cache = Cache::default();
        let now = Instant::now();
        assert_eq!(cache.status(&src("a"), now), Status::Absent);
        assert_eq!(cache.lookup(&src("a"), now), None);
    }

    #[test]
    fn a_started_source_is_pending() {
        let mut cache = Cache::default();
        let now = Instant::now();
        cache.start(&src("a"));
        assert_eq!(cache.status(&src("a"), now), Status::Pending);
        assert_eq!(cache.lookup(&src("a"), now), Some(Lookup::Pending));
    }

    #[test]
    fn a_settled_picture_is_ready_and_shared() {
        let mut cache = Cache::default();
        let now = Instant::now();
        ready(&mut cache, "a");
        let (Some(Lookup::Ready(first)), Some(Lookup::Ready(second))) =
            (cache.lookup(&src("a"), now), cache.lookup(&src("a"), now))
        else {
            panic!("not ready");
        };
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(cache.status(&src("a"), now), Status::Ready);
    }

    #[test]
    fn a_failure_is_retried_after_sixty_seconds() {
        let mut cache = Cache::default();
        let start = Instant::now();
        cache.start(&src("a"));
        cache.fail(&src("a"), start);
        let before = start + Duration::from_secs(59);
        let after = start + Duration::from_secs(60);
        assert_eq!(cache.status(&src("a"), before), Status::Failed);
        assert_eq!(cache.lookup(&src("a"), before), Some(Lookup::Failed));
        assert_eq!(cache.status(&src("a"), after), Status::Absent);
        assert_eq!(cache.lookup(&src("a"), after), None);
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn the_least_recently_used_source_is_evicted() {
        let mut cache = Cache::default();
        let now = Instant::now();
        for index in 0..CAPACITY {
            ready(&mut cache, &index.to_string());
        }
        assert!(cache.lookup(&src("0"), now).is_some());
        ready(&mut cache, "new");
        assert_eq!(cache.len(), CAPACITY);
        assert_eq!(cache.status(&src("0"), now), Status::Ready);
        assert_eq!(cache.status(&src("1"), now), Status::Absent);
        assert_eq!(cache.status(&src("new"), now), Status::Ready);
    }

    #[test]
    fn a_pending_source_is_never_evicted() {
        let mut cache = Cache::default();
        let now = Instant::now();
        cache.start(&src("loading"));
        for index in 0..=CAPACITY {
            ready(&mut cache, &index.to_string());
        }
        assert_eq!(cache.status(&src("loading"), now), Status::Pending);
        assert_eq!(cache.len(), CAPACITY);
    }

    #[test]
    fn an_evicted_source_that_settles_is_inserted_again() {
        let mut cache = Cache::default();
        let now = Instant::now();
        cache.settle(&src("late"), picture());
        assert_eq!(cache.status(&src("late"), now), Status::Ready);
    }
}
