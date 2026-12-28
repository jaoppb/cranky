//! The few threads pictures are read on, kept and reused: the allocator holds on to memory for
//! every thread that ever ran.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Weak};

use cranky_images::domain::picture::Picture;
use tokio::sync::oneshot;

use super::{Read, Source};

/// The most threads that read at once, the given-up ones included: a path that never answers
/// takes a thread for good, and apps can name it again and again.
pub(super) const WORKERS: usize = 4;

/// What one thread is asked to read, and how to reach it again afterwards.
struct Job {
    sources: Vec<Source>,
    read: Read,
    loaded: oneshot::Sender<Option<Picture>>,
    back: Sender<Self>,
}

type Idle = Mutex<Vec<Sender<Job>>>;

/// The threads, started as they are needed. They end when the last clone of this is dropped and
/// their load, if any, returns.
#[derive(Clone, Default)]
pub(super) struct Workers {
    idle: Arc<Idle>,
    started: Arc<AtomicUsize>,
}

/// A thread with nothing to do.
pub(super) struct Worker(Sender<Job>);

impl Workers {
    /// An idle thread, else a new one; `None` when [`WORKERS`] are all busy.
    pub(super) fn free(&self) -> Option<Worker> {
        let idle = self.idle.lock().ok()?.pop();
        idle.map(Worker).or_else(|| self.start())
    }

    fn start(&self) -> Option<Worker> {
        let more = |started: usize| (started < WORKERS).then(|| started.saturating_add(1));
        self.started
            .try_update(Ordering::SeqCst, Ordering::SeqCst, more)
            .ok()?;
        let (jobs, taken) = mpsc::channel();
        let idle = Arc::downgrade(&self.idle);
        std::thread::Builder::new()
            .name("cranky-picture".to_owned())
            .spawn(move || work(&taken, &idle))
            .ok()?;
        Some(Worker(jobs))
    }
}

impl std::fmt::Debug for Workers {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Workers")
            .field("started", &self.started)
            .finish_non_exhaustive()
    }
}

impl Worker {
    /// Reads the first of `sources` that loads and sends it; `None` when the thread is gone.
    pub(super) fn run(
        self,
        sources: Vec<Source>,
        (read, loaded): (Read, oneshot::Sender<Option<Picture>>),
    ) -> Option<()> {
        let back = self.0.clone();
        let job = Job {
            sources,
            read,
            loaded,
            back,
        };
        self.0.send(job).ok()
    }
}

/// Does jobs until nothing can send one any more.
fn work(jobs: &Receiver<Job>, idle: &Weak<Idle>) {
    for job in jobs {
        let picture = job.sources.iter().find_map(|source| (job.read)(source));
        // Idle before the answer, so the next load finds this thread.
        rest(idle, job.back);
        let _ = job.loaded.send(picture);
    }
}

fn rest(idle: &Weak<Idle>, back: Sender<Job>) {
    if let Some(idle) = idle.upgrade()
        && let Ok(mut idle) = idle.lock()
    {
        idle.push(back);
    }
}
