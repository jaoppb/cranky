//! A hand-written image store: the answers a test sets, and a counter it bumps when a load
//! "ends".
use cranky_images::domain::picture::{Lookup, Status};
use cranky_images::domain::source::ImageSrc;
use cranky_images::ports::ImageStorePort;
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::sync::watch;

/// An [`ImageStorePort`] that answers what the test last [`set`](Self::set) for each source, and
/// [`Pending`](Lookup::Pending) for one it was never told about.
#[derive(Debug)]
pub struct FakeImageStore {
    answers: Mutex<HashMap<ImageSrc, Lookup>>,
    settled: watch::Sender<u64>,
}

impl Default for FakeImageStore {
    fn default() -> Self {
        Self {
            answers: Mutex::default(),
            settled: watch::channel(0).0,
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
}
