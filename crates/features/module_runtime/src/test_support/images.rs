//! A hand-written image store: the answers a test sets, and a counter it bumps when a load
//! "ends".
use cranky_images::domain::picture::{Lookup, Status};
use cranky_images::domain::source::ImageSrc;
use cranky_images::ports::{ImageStorePort, SourceHold};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

/// An [`ImageStorePort`] that answers what the test last [`set`](Self::set) for each source, and
/// [`Pending`](Lookup::Pending) for one it was never told about.
#[derive(Debug)]
pub struct FakeImageStore {
    answers: Mutex<HashMap<ImageSrc, Lookup>>,
    settled: watch::Sender<u64>,
    held: Arc<Mutex<Vec<ImageSrc>>>,
}

impl Default for FakeImageStore {
    fn default() -> Self {
        Self {
            answers: Mutex::default(),
            settled: watch::channel(0).0,
            held: Arc::default(),
        }
    }
}

impl FakeImageStore {
    /// Makes the store answer `lookup` for `src` from now on, and wakes whoever listens to
    /// [`settled`](ImageStorePort::settled).
    pub fn set(&self, src: &ImageSrc, lookup: Lookup) {
        if let Ok(mut answers) = self.answers.lock() {
            answers.insert(src.clone(), lookup);
        }
        self.settled
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    /// Makes the store forget `src`, as it does a failure old enough to be retried.
    pub fn forget(&self, src: &ImageSrc) {
        if let Ok(mut answers) = self.answers.lock() {
            answers.remove(src);
        }
    }

    /// Every source held now, once per hold of it, sorted.
    #[must_use]
    pub fn held(&self) -> Vec<String> {
        let mut held: Vec<String> = self.held.lock().map_or_else(
            |_| Vec::new(),
            |held| held.iter().map(|src| src.as_str().to_owned()).collect(),
        );
        held.sort();
        held
    }

    fn answer(&self, src: &ImageSrc) -> Option<Lookup> {
        self.answers.lock().ok()?.get(src).cloned()
    }
}

impl ImageStorePort for FakeImageStore {
    fn lookup(&self, src: &ImageSrc) -> Lookup {
        self.answer(src).unwrap_or(Lookup::Pending)
    }

    fn status(&self, src: &ImageSrc) -> Status {
        match self.answer(src) {
            None => Status::Absent,
            Some(Lookup::Pending) => Status::Pending,
            Some(Lookup::Ready(_)) => Status::Ready,
            Some(Lookup::Failed) => Status::Failed,
        }
    }

    fn settled(&self) -> watch::Receiver<u64> {
        self.settled.subscribe()
    }

    fn hold(&self, sources: Vec<ImageSrc>) -> SourceHold {
        if let Ok(mut held) = self.held.lock() {
            held.extend(sources.iter().cloned());
        }
        let held = Arc::clone(&self.held);
        SourceHold::new(move || release_all(&held, &sources))
    }
}

fn release_all(held: &Mutex<Vec<ImageSrc>>, sources: &[ImageSrc]) {
    let Ok(mut held) = held.lock() else {
        return;
    };
    for src in sources {
        release(&mut held, src);
    }
}

fn release(held: &mut Vec<ImageSrc>, src: &ImageSrc) {
    if let Some(index) = held.iter().position(|kept| kept == src) {
        held.swap_remove(index);
    }
}
