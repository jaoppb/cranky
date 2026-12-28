//! The cache of decoded pictures and its limits.

use super::limits::ImageLimits;
use super::picture::{Lookup, Picture, Status};
use super::source::ImageSrc;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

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
/// needs the time takes it. A source that is held is never evicted, however many there are.
#[derive(Debug, Default)]
pub(crate) struct Cache {
    entries: HashMap<ImageSrc, Entry>,
    counter: u64,
    limits: ImageLimits,
    /// Changes each time the limits do, so a load started under others is told apart.
    generation: u64,
    /// How many holds each source has.
    holds: HashMap<ImageSrc, usize>,
    overflow: Overflow,
}

/// Whether more sources are held than the cache is meant to keep.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Overflow {
    #[default]
    Within,
    Over,
}

impl Cache {
    /// Takes `limits` as the ones in force, dropping every source loaded under others.
    pub(crate) fn follow(&mut self, limits: ImageLimits) {
        if limits == self.limits {
            return;
        }
        self.limits = limits;
        self.generation = self.generation.wrapping_add(1);
        self.entries.clear();
    }

    /// The limits in force and the generation a load started now belongs to.
    pub(crate) const fn limits(&self) -> (ImageLimits, u64) {
        (self.limits, self.generation)
    }

    /// Keeps every source of `sources` until [`Cache::release`] is given them; `true` when this
    /// is what took the held sources past the number the cache keeps.
    pub(crate) fn hold(&mut self, sources: &[ImageSrc]) -> bool {
        for src in sources {
            let count = self.holds.entry(src.clone()).or_default();
            *count = count.saturating_add(1);
        }
        let now = self.overflow_now();
        let before = std::mem::replace(&mut self.overflow, now);
        before == Overflow::Within && self.overflow == Overflow::Over
    }

    /// Lets go of one hold of every source of `sources`.
    pub(crate) fn release(&mut self, sources: &[ImageSrc]) {
        for src in sources {
            self.release_one(src);
        }
        self.overflow = self.overflow_now();
        self.trim();
    }

    fn release_one(&mut self, src: &ImageSrc) {
        let Some(count) = self.holds.get_mut(src) else {
            return;
        };
        *count = count.saturating_sub(1);
        if *count == 0 {
            self.holds.remove(src);
        }
    }

    fn overflow_now(&self) -> Overflow {
        if self.holds.len() > self.limits.cache_entries() {
            Overflow::Over
        } else {
            Overflow::Within
        }
    }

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
        self.trim();
    }

    fn trim(&mut self) {
        while self.entries.len() > self.limits.cache_entries() && self.evict_oldest() {}
    }

    const fn next_use(&mut self) -> u64 {
        self.counter = self.counter.wrapping_add(1);
        self.counter
    }

    /// Drops the least recently used source that is neither loading nor held; whether there was one.
    fn evict_oldest(&mut self) -> bool {
        let oldest = self
            .entries
            .iter()
            .filter(|(src, entry)| {
                !matches!(entry.state, State::Pending) && !self.holds.contains_key(*src)
            })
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

    fn capacity() -> usize {
        ImageLimits::default().cache_entries()
    }

    fn all_ready(cache: &mut Cache, names: &[&str]) {
        for name in names {
            ready(cache, name);
        }
    }

    fn fill(cache: &mut Cache, count: usize) {
        for index in 0..count {
            ready(cache, &index.to_string());
        }
    }

    #[test]
    fn a_held_source_is_never_evicted_and_is_again_once_released() {
        let mut cache = Cache::default();
        cache.follow(ImageLimits::new(512, 1, 2));
        let now = Instant::now();
        let held = [src("a"), src("b"), src("c")];
        assert!(cache.hold(&held), "the third source is one too many");
        assert!(!cache.hold(&held), "it is said once");
        all_ready(&mut cache, &["a", "b", "c", "d"]);
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.status(&src("d"), now), Status::Absent);

        cache.release(&held);
        assert_eq!(cache.len(), 3, "one hold is left");
        cache.release(&held);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.status(&src("a"), now), Status::Absent);
    }

    #[test]
    fn other_limits_drop_every_source_and_start_a_generation() {
        let mut cache = Cache::default();
        let now = Instant::now();
        ready(&mut cache, "a");
        cache.follow(ImageLimits::default());
        assert_eq!(cache.status(&src("a"), now), Status::Ready);
        let (_, before) = cache.limits();

        cache.follow(ImageLimits::new(1024, 1, 8));

        assert_eq!(cache.status(&src("a"), now), Status::Absent);
        assert_eq!(cache.limits().0.max_side(), 1024);
        assert_ne!(cache.limits().1, before);
    }

    #[test]
    fn the_cache_keeps_as_many_sources_as_the_limits_say() {
        let mut cache = Cache::default();
        cache.follow(ImageLimits::new(512, 1, 8));
        fill(&mut cache, 20);
        assert_eq!(cache.len(), 8);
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
        for index in 0..capacity() {
            ready(&mut cache, &index.to_string());
        }
        assert!(cache.lookup(&src("0"), now).is_some());
        ready(&mut cache, "new");
        assert_eq!(cache.len(), capacity());
        assert_eq!(cache.status(&src("0"), now), Status::Ready);
        assert_eq!(cache.status(&src("1"), now), Status::Absent);
        assert_eq!(cache.status(&src("new"), now), Status::Ready);
    }

    #[test]
    fn a_pending_source_is_never_evicted() {
        let mut cache = Cache::default();
        let now = Instant::now();
        cache.start(&src("loading"));
        for index in 0..=capacity() {
            ready(&mut cache, &index.to_string());
        }
        assert_eq!(cache.status(&src("loading"), now), Status::Pending);
        assert_eq!(cache.len(), capacity());
    }

    #[test]
    fn an_evicted_source_that_settles_is_inserted_again() {
        let mut cache = Cache::default();
        let now = Instant::now();
        cache.settle(&src("late"), picture());
        assert_eq!(cache.status(&src("late"), now), Status::Ready);
    }
}
