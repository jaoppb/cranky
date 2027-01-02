//! The thread that writes the owners, and the wait after the disk fails.
use super::Clock;
use super::disk::{self, Disk, DiskError};
use super::owner::OwnerFile;
use crate::adapters::lock;
use crate::domain::{Backoff, OwnerName};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

/// The name of the writer thread.
const THREAD: &str = "cranky-store";

/// What the thread is told while it sleeps.
#[derive(Default)]
enum Order {
    #[default]
    Sleep,
    Look,
    Stop,
}

#[derive(Default)]
struct Thread {
    order: Order,
    handle: Option<JoinHandle<()>>,
}

/// The owners of a store and everything that touches their files.
pub(super) struct Writer {
    folder: PathBuf,
    clock: Box<dyn Clock>,
    start: fn(Arc<Self>) -> Option<JoinHandle<()>>,
    owners: Mutex<BTreeMap<OwnerName, Arc<OwnerFile>>>,
    /// Held while files are written or deleted, never by a read or a change of memory.
    disk: Mutex<Backoff>,
    thread: Mutex<Thread>,
    wake: Condvar,
}

impl Writer {
    pub(super) fn new(folder: PathBuf, clock: Box<dyn Clock>) -> Self {
        Self {
            folder,
            clock,
            start: spawn,
            owners: Mutex::default(),
            disk: Mutex::default(),
            thread: Mutex::default(),
            wake: Condvar::new(),
        }
    }

    /// The writer with no thread of its own, for a test that writes when it says so.
    #[cfg(test)]
    pub(super) fn without_thread(mut self) -> Self {
        self.start = |_| None;
        self
    }

    #[cfg(test)]
    pub(super) fn has_thread(&self) -> bool {
        lock(&self.thread).handle.is_some()
    }

    /// The file of `owner`, read the first time it is asked for.
    pub(super) fn file(&self, owner: &OwnerName) -> Arc<OwnerFile> {
        let mut owners = lock(&self.owners);
        let file = owners
            .entry(owner.clone())
            .or_insert_with(|| Arc::new(disk::load(&self.folder, owner)));
        let file = Arc::clone(file);
        drop(owners);
        file
    }

    pub(super) fn folder(&self) -> &Path {
        &self.folder
    }

    /// The owners with data in memory, written or not.
    pub(super) fn holding(&self) -> BTreeSet<OwnerName> {
        let owners = lock(&self.owners);
        let holding = owners
            .iter()
            .filter(|(_name, file)| file.holds_data())
            .map(|(name, _file)| name.clone())
            .collect();
        drop(owners);
        holding
    }

    pub(super) fn now(&self) -> Instant {
        self.clock.now()
    }

    /// Has the thread look at the owners again, starting it the first time.
    pub(super) fn wake(writer: &Arc<Self>) {
        let mut thread = lock(&writer.thread);
        if matches!(thread.order, Order::Stop) {
            return;
        }
        thread.order = Order::Look;
        if thread.handle.is_none() {
            thread.handle = (writer.start)(Arc::clone(writer));
        }
        drop(thread);
        writer.wake.notify_all();
    }

    /// Writes every owner that is due, and returns when the next one is.
    pub(super) fn write_due(&self) -> Option<Instant> {
        let mut backoff = lock(&self.disk);
        let now = self.now();
        if backoff.until().is_none_or(|until| until <= now) {
            self.write_owners(&mut backoff, now);
        }
        let next = self.files().iter().filter_map(|file| file.due(now)).min();
        let until = backoff.until();
        drop(backoff);
        next.map(|due| until.map_or(due, |until| due.max(until)))
    }

    /// Writes the owners due at `now`. Every one is tried, so one that keeps failing does not
    /// keep the others from the disk.
    fn write_owners(&self, backoff: &mut Backoff, now: Instant) {
        let due = |file: &Arc<OwnerFile>| file.due(now).is_some_and(|due| due <= now);
        let files = self.files();
        let outcome = flush_all(files.iter().filter(|file| due(file)));
        let _logged = self.record(backoff, outcome);
    }

    /// Runs `work` on the disk now, even during a wait, and records how it went.
    pub(super) fn attempt(
        &self,
        work: impl FnOnce() -> Result<Disk, DiskError>,
    ) -> Result<(), DiskError> {
        let mut backoff = lock(&self.disk);
        self.record(&mut backoff, work())
    }

    pub(super) fn stop(&self) {
        let handle = self.order_stop();
        if handle.is_some_and(|handle| handle.join().is_err()) {
            log_thread_died();
        }
        let mut backoff = lock(&self.disk);
        let outcome = flush_all(self.files().iter());
        let _logged = self.record(&mut backoff, outcome);
    }

    /// Tells the thread to end, and takes it.
    fn order_stop(&self) -> Option<JoinHandle<()>> {
        let mut thread = lock(&self.thread);
        thread.order = Order::Stop;
        self.wake.notify_all();
        thread.handle.take()
    }

    fn files(&self) -> Vec<Arc<OwnerFile>> {
        lock(&self.owners).values().cloned().collect()
    }

    /// Lengthens or ends the wait after `outcome`, and logs the first failure and the recovery.
    fn record(
        &self,
        backoff: &mut Backoff,
        outcome: Result<Disk, DiskError>,
    ) -> Result<(), DiskError> {
        match outcome {
            Ok(Disk::Untouched) => Ok(()),
            Ok(Disk::Touched) => {
                recover(backoff);
                Ok(())
            }
            Err(error) => {
                self.fail(backoff, &error);
                Err(error)
            }
        }
    }

    fn fail(&self, backoff: &mut Backoff, error: &DiskError) {
        if backoff.fail(self.now()) {
            log_failed(error);
        }
    }

    /// Writes what is due, then sleeps until the next is, or until woken, or ends.
    fn run(&self) {
        while self.sleep_until(self.write_due()) == Wake::Look {}
    }

    fn sleep_until(&self, next: Option<Instant>) -> Wake {
        let mut thread = self.wait(lock(&self.thread), next);
        if matches!(thread.order, Order::Stop) {
            return Wake::Stop;
        }
        thread.order = Order::Sleep;
        Wake::Look
    }

    /// Releases `thread` until there is an order, or until `next`.
    fn wait<'a>(
        &self,
        thread: MutexGuard<'a, Thread>,
        next: Option<Instant>,
    ) -> MutexGuard<'a, Thread> {
        let asleep = |thread: &mut Thread| matches!(thread.order, Order::Sleep);
        let Some(next) = next else {
            let woken = self.wake.wait_while(thread, asleep);
            return woken.unwrap_or_else(PoisonError::into_inner);
        };
        let wait = next.saturating_duration_since(self.now());
        let woken = self.wake.wait_timeout_while(thread, wait, asleep);
        woken.unwrap_or_else(PoisonError::into_inner).0
    }
}

/// Flushes every one of `files`; a failure is the outcome, so the wait after it is not ended by
/// the success of another owner.
fn flush_all<'a>(files: impl Iterator<Item = &'a Arc<OwnerFile>>) -> Result<Disk, DiskError> {
    let start = (Disk::Untouched, None);
    let (disk, failure) = files.map(|file| file.flush()).fold(start, tally);
    failure.map_or(Ok(disk), Err)
}

/// Adds `outcome` to what was touched so far and the first failure.
fn tally(
    (touched, failure): (Disk, Option<DiskError>),
    outcome: Result<Disk, DiskError>,
) -> (Disk, Option<DiskError>) {
    match outcome {
        Ok(disk) => (touched.and(disk), failure),
        Err(error) => (touched, failure.or(Some(error))),
    }
}

fn recover(backoff: &mut Backoff) {
    if backoff.succeed() {
        log_recovered();
    }
}

/// Why the thread woke.
#[derive(Debug, PartialEq, Eq)]
enum Wake {
    Look,
    Stop,
}

impl fmt::Debug for Writer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Writer")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

/// Starts the writer thread; without one, changes are written when the store stops.
fn spawn(writer: Arc<Writer>) -> Option<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(THREAD.to_string())
        .spawn(move || writer.run())
        .inspect_err(log_no_thread)
        .ok()
}

/// Logs that the writer thread could not start, at warn level.
///
/// Out of line to keep its caller under `cognitive_complexity`.
fn log_no_thread(error: &std::io::Error) {
    tracing::warn!("Saved data is written only when the bar stops, no thread: {error}");
}

/// Logs that the writer thread panicked, at error level.
///
/// Out of line to keep its caller under `cognitive_complexity`.
fn log_thread_died() {
    tracing::error!("The thread that writes saved data panicked.");
}

/// Logs the first failed write or deletion, at warn level.
///
/// Out of line to keep its caller under `cognitive_complexity`.
fn log_failed(error: &DiskError) {
    tracing::warn!("Saved data stays in memory and is tried again later: {error}");
}

/// Logs that the disk works again, at info level.
///
/// Out of line to keep its caller under `cognitive_complexity`.
fn log_recovered() {
    tracing::info!("Saved data is written again.");
}
