//! A file watcher that also watches directories created after it started.
//!
//! `notify` cannot watch a path that does not exist, so a directory that is missing when the
//! watch is asked for would otherwise stay unwatched until a restart. [`LateWatcher`] watches the
//! nearest existing ancestor of such a directory instead and moves the watch down, one level at
//! a time, as the directories appear.

use notify::event::ModifyKind;
use notify::{
    Config, Event, EventHandler, EventKind, RecommendedWatcher, RecursiveMode, Watcher, WatcherKind,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

/// What [`Inner`] needs of the watcher that really watches: add and drop the watch of a
/// directory.
trait WatchBackend {
    /// Watches the files directly inside `dir`.
    fn watch_dir(&mut self, dir: &Path) -> notify::Result<()>;

    /// Stops watching `dir`.
    fn unwatch_dir(&mut self, dir: &Path) -> notify::Result<()>;
}

impl WatchBackend for RecommendedWatcher {
    fn watch_dir(&mut self, dir: &Path) -> notify::Result<()> {
        Watcher::watch(self, dir, RecursiveMode::NonRecursive)
    }

    fn unwatch_dir(&mut self, dir: &Path) -> notify::Result<()> {
        Watcher::unwatch(self, dir)
    }
}

/// A watcher whose [`watch`](Watcher::watch) accepts a directory that does not exist yet.
///
/// Only the files directly inside a watched directory are reported, as with a non-recursive
/// watch, never what happens next to it in an ancestor that is watched on its behalf. When a
/// directory appears after the watch was asked for, every file already in it is reported once as
/// modified, since it may have been written before the watch landed.
pub struct LateWatcher {
    shared: Arc<Shared>,
}

/// What a [`LateWatcher`] shares with the thread that settles its pending directories.
struct Shared {
    inner: Mutex<Inner<RecommendedWatcher>>,
    /// Signalled whenever settling may have emptied the pending directories.
    settled: Condvar,
}

impl LateWatcher {
    /// Waits until every directory asked for is watched, `timeout` at most, and says whether
    /// it is: a directory that does not exist yet keeps the watcher unsettled, and writes into
    /// a directory that was created are only seen from the moment this returns `true`.
    #[must_use]
    pub fn wait_settled(&self, timeout: Duration) -> bool {
        let outcome = self
            .shared
            .settled
            .wait_timeout_while(lock(&self.shared.inner), timeout, |inner| {
                !inner.pending.is_empty()
            })
            .unwrap_or_else(PoisonError::into_inner)
            .1;
        !outcome.timed_out()
    }
}

impl std::fmt::Debug for LateWatcher {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LateWatcher")
            .finish_non_exhaustive()
    }
}

impl Watcher for LateWatcher {
    fn new<F: EventHandler>(handler: F, config: Config) -> notify::Result<Self> {
        let (event_tx, event_rx) = mpsc::channel();
        let watcher = RecommendedWatcher::new(
            move |result| {
                let _ = event_tx.send(result);
            },
            config,
        )?;
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner::new(watcher, Box::new(handler))),
            settled: Condvar::new(),
        });
        spawn_pump(event_rx, Arc::downgrade(&shared)).map_err(notify::Error::io)?;
        Ok(Self { shared })
    }

    /// Watches the files directly inside `path` now, or as soon as it exists; the
    /// `recursive_mode` is ignored, the watch is never recursive.
    fn watch(&mut self, path: &Path, _recursive_mode: RecursiveMode) -> notify::Result<()> {
        lock(&self.shared.inner).add(path)
    }

    fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        lock(&self.shared.inner).remove(path)
    }

    fn kind() -> WatcherKind {
        RecommendedWatcher::kind()
    }
}

/// The state behind a [`LateWatcher`], shared with the thread that settles pending directories.
struct Inner<B: WatchBackend> {
    backend: B,
    handler: Box<dyn EventHandler>,
    /// Directories asked for that do not exist yet.
    pending: Vec<PathBuf>,
    /// Directories being watched.
    attached: Vec<PathBuf>,
    /// Ancestors watched on behalf of the pending directories.
    ancestors: Vec<PathBuf>,
}

impl<B: WatchBackend> Inner<B> {
    const fn new(backend: B, handler: Box<dyn EventHandler>) -> Self {
        Self {
            backend,
            handler,
            pending: Vec::new(),
            attached: Vec::new(),
            ancestors: Vec::new(),
        }
    }

    /// Watches `dir` now when it exists, else once it appears.
    fn add(&mut self, dir: &Path) -> notify::Result<()> {
        if dir.is_dir() {
            return self.attach(dir);
        }
        self.pending.push(dir.to_path_buf());
        self.settle();
        Ok(())
    }

    fn remove(&mut self, dir: &Path) -> notify::Result<()> {
        self.pending.retain(|pending| pending != dir);
        if !self.attached.iter().any(|attached| attached == dir) {
            return Ok(());
        }
        self.attached.retain(|attached| attached != dir);
        self.backend.unwatch_dir(dir)
    }

    fn attach(&mut self, dir: &Path) -> notify::Result<()> {
        self.backend.watch_dir(dir)?;
        self.attached.push(dir.to_path_buf());
        Ok(())
    }

    /// Attaches every pending directory that exists, and moves the watch of the others to their
    /// nearest existing ancestor; a directory that appeared meanwhile is attached at once.
    fn settle(&mut self) {
        let pending = std::mem::take(&mut self.pending);
        self.pending = pending
            .into_iter()
            .filter(|dir| self.settle_one(dir).is_err())
            .collect();
    }

    /// Attaches `dir` and reports the files in it, or fails when it does not exist yet.
    fn settle_one(&mut self, dir: &Path) -> notify::Result<()> {
        self.watch_ancestors(dir);
        if !dir.is_dir() {
            return Err(notify::Error::path_not_found());
        }
        self.attach(dir)?;
        self.report_existing_files(dir);
        Ok(())
    }

    /// Watches the nearest existing ancestor of `dir`, and the next one down for as long as one
    /// appeared while the last was being watched: a directory created before a watch landed
    /// raises no event for it to deliver, so the nearest ancestor is looked up again after
    /// each watch added, until `dir` exists or the nearest ancestor is already watched.
    fn watch_ancestors(&mut self, dir: &Path) {
        while !dir.is_dir() && self.watch_nearest_ancestor(dir) {}
    }

    /// Watches the nearest existing ancestor of `dir` unless it is, and says whether it added
    /// a watch.
    fn watch_nearest_ancestor(&mut self, dir: &Path) -> bool {
        let Some(ancestor) = dir.ancestors().skip(1).find(|candidate| candidate.is_dir()) else {
            return false;
        };
        if self.ancestors.iter().any(|watched| watched == ancestor)
            || self.backend.watch_dir(ancestor).is_err()
        {
            return false;
        }
        self.ancestors.push(ancestor.to_path_buf());
        true
    }

    /// Reports the files of `dir` as modified in one event.
    fn report_existing_files(&mut self, dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .collect();
        if files.is_empty() {
            return;
        }
        let mut event = Event::new(EventKind::Modify(ModifyKind::Any));
        event.paths = files;
        self.handler.handle_event(Ok(event));
    }

    /// Passes on what happened inside an attached directory, then attaches the directories the
    /// event made appear.
    fn on_event(&mut self, result: notify::Result<Event>) {
        let event = match result {
            Ok(event) => event,
            Err(error) => return self.handler.handle_event(Err(error)),
        };
        let paths: Vec<PathBuf> = event
            .paths
            .iter()
            .filter(|path| self.is_inside_attached(path))
            .cloned()
            .collect();
        if !paths.is_empty() {
            self.handler.handle_event(Ok(Event { paths, ..event }));
        }
        self.settle();
    }

    fn is_inside_attached(&self, path: &Path) -> bool {
        path.parent()
            .is_some_and(|parent| self.attached.iter().any(|dir| dir == parent))
    }
}

fn lock<B: WatchBackend>(inner: &Mutex<Inner<B>>) -> MutexGuard<'_, Inner<B>> {
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hands each event of the watcher to its [`Inner`] until the watcher is dropped.
///
/// Settling cannot happen in the `notify` callback itself: adding a watch from the thread that
/// delivers events waits on that same thread.
fn spawn_pump(
    event_rx: mpsc::Receiver<notify::Result<Event>>,
    shared: Weak<Shared>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("late-watcher".into())
        .spawn(move || pump(&event_rx, &shared))
        .map(drop)
}

/// Settles on each event received until the watcher, or its sender, is gone.
fn pump(event_rx: &mpsc::Receiver<notify::Result<Event>>, shared: &Weak<Shared>) {
    while let Ok(result) = event_rx.recv() {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        lock(&shared.inner).on_event(result);
        shared.settled.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::TestHome;
    use notify::event::CreateKind;

    /// Long enough for a loaded machine to deliver an event that is bound to arrive.
    const EXPECTED: Duration = Duration::from_secs(30);
    /// How long to watch for an event that must not arrive.
    const UNEXPECTED: Duration = Duration::from_millis(500);

    type Reports = mpsc::Receiver<Event>;

    /// A watcher over `dirs` and the modifications it reports.
    fn watch(dirs: &[&Path]) -> (LateWatcher, Reports) {
        let (tx, rx) = mpsc::channel();
        let mut watcher = LateWatcher::new(
            move |result: notify::Result<Event>| {
                let _ = result
                    .ok()
                    .filter(|event| event.kind.is_modify())
                    .map(|event| tx.send(event));
            },
            Config::default(),
        )
        .unwrap();
        for dir in dirs {
            watcher.watch(dir, RecursiveMode::NonRecursive).unwrap();
        }
        (watcher, rx)
    }

    /// Asserts that `watcher` settles, then that writing `file` is reported.
    fn assert_write_is_reported(watcher: &LateWatcher, rx: &Reports, file: &Path) {
        assert!(watcher.wait_settled(EXPECTED), "the watcher never settled");
        std::fs::write(file, "-- written").unwrap();
        let event = rx.recv_timeout(EXPECTED).unwrap();
        assert_eq!(event.paths, vec![file.to_path_buf()]);
    }

    #[test]
    fn a_directory_created_after_the_watch_is_watched() {
        let home = TestHome::new("late-watcher-child");
        let dir = home.path().join("modules");
        let (watcher, rx) = watch(&[&dir]);

        std::fs::create_dir(&dir).unwrap();

        assert_write_is_reported(&watcher, &rx, &dir.join("clock.lua"));
    }

    #[test]
    fn a_directory_whose_parents_are_missing_is_watched_once_they_all_exist() {
        let home = TestHome::new("late-watcher-nested");
        let dir = home.path().join("config/cranky/styles");
        let (watcher, rx) = watch(&[&dir]);

        std::fs::create_dir_all(&dir).unwrap();

        assert_write_is_reported(&watcher, &rx, &dir.join("clock.css"));
    }

    #[test]
    fn what_happens_beside_a_pending_directory_is_not_reported() {
        let home = TestHome::new("late-watcher-sibling");
        let dir = home.path().join("modules");
        let (_watcher, rx) = watch(&[&dir]);

        std::fs::write(home.path().join("config.toml"), "edited").unwrap();

        assert!(rx.recv_timeout(UNEXPECTED).is_err());
    }

    #[test]
    fn a_directory_that_exists_is_watched_without_reporting_its_files() {
        let home = TestHome::new("late-watcher-existing");
        let dir = home.path().join("modules");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("clock.lua"), "-- before").unwrap();
        let (watcher, rx) = watch(&[&dir]);

        assert!(rx.recv_timeout(UNEXPECTED).is_err());
        assert_write_is_reported(&watcher, &rx, &dir.join("clock.lua"));
    }

    #[test]
    fn an_unwatched_directory_is_no_longer_reported() {
        let home = TestHome::new("late-watcher-unwatch");
        let dir = home.path().join("modules");
        std::fs::create_dir(&dir).unwrap();
        let (mut watcher, rx) = watch(&[&dir]);

        watcher.unwatch(&dir).unwrap();
        std::fs::write(dir.join("clock.lua"), "-- after").unwrap();

        assert!(rx.recv_timeout(UNEXPECTED).is_err());
    }

    #[test]
    fn a_watcher_with_nothing_pending_is_settled() {
        let home = TestHome::new("late-watcher-settled");
        let (watcher, _rx) = watch(&[home.path()]);

        assert!(watcher.wait_settled(Duration::ZERO));
    }

    #[test]
    fn a_watcher_with_a_missing_directory_is_not_settled() {
        let home = TestHome::new("late-watcher-unsettled");
        let (watcher, _rx) = watch(&[&home.path().join("modules")]);

        assert!(!watcher.wait_settled(Duration::from_millis(50)));
    }

    /// A backend that records the directories it is asked to watch, and lets a test create
    /// directories at the moment a watch is added, which is when a real one can race them.
    struct Recording {
        watched: Vec<PathBuf>,
        on_watch: Box<dyn FnMut(&Path)>,
    }

    impl WatchBackend for Recording {
        fn watch_dir(&mut self, dir: &Path) -> notify::Result<()> {
            self.watched.push(dir.to_path_buf());
            (self.on_watch)(dir);
            Ok(())
        }

        fn unwatch_dir(&mut self, dir: &Path) -> notify::Result<()> {
            self.watched.retain(|watched| watched != dir);
            Ok(())
        }
    }

    /// An [`Inner`] over a [`Recording`] that runs `on_watch`, and the events it reports.
    fn recording(on_watch: impl FnMut(&Path) + 'static) -> (Inner<Recording>, Reports) {
        let (tx, rx) = mpsc::channel();
        let backend = Recording {
            watched: Vec::new(),
            on_watch: Box::new(on_watch),
        };
        let handler = move |result: notify::Result<Event>| {
            let _ = result.map(|event| tx.send(event));
        };
        (Inner::new(backend, Box::new(handler)), rx)
    }

    /// A hook that creates `made`, with its parents, when `trigger` is watched.
    fn creating_when_watched(trigger: PathBuf, made: PathBuf) -> impl FnMut(&Path) {
        move |watched| create_when_equal((watched, &trigger), &made)
    }

    /// Creates `made`, with its parents, when the two paths of `pair` are the same.
    fn create_when_equal(pair: (&Path, &Path), made: &Path) {
        if pair.0 == pair.1 {
            std::fs::create_dir_all(made).unwrap();
        }
    }

    /// The directory whose parents `home` has none of yet.
    fn nested(home: &TestHome) -> PathBuf {
        home.path().join(".config/cranky/modules")
    }

    /// A directory created before the watch of its ancestor landed raises no event, so the
    /// watch has to move down to it at once: the one place a missed directory is lost for good.
    #[test]
    fn an_ancestor_that_appears_while_the_first_is_watched_is_watched_in_turn() {
        let home = TestHome::new("late-watcher-intermediate");
        let (root, dir) = (home.path().to_path_buf(), nested(&home));
        let made = root.join(".config/cranky");
        let (mut inner, _rx) = recording(creating_when_watched(root, made));

        inner.add(&dir).unwrap();

        let cranky = home.path().join(".config/cranky");
        assert_eq!(inner.backend.watched, [home.path().to_path_buf(), cranky]);
        assert_eq!(inner.pending, [dir]);
    }

    /// What follows the case above: the directory appears inside the ancestor that was moved
    /// down to, and that ancestor's event attaches it.
    #[test]
    fn a_directory_created_in_the_moved_down_ancestor_is_attached_by_its_event() {
        let home = TestHome::new("late-watcher-moved-down");
        let (root, dir) = (home.path().to_path_buf(), nested(&home));
        let made = root.join(".config/cranky");
        let (mut inner, _rx) = recording(creating_when_watched(root, made));
        inner.add(&dir).unwrap();
        std::fs::create_dir(&dir).unwrap();

        let created = Event::new(EventKind::Create(CreateKind::Folder)).add_path(dir.clone());
        inner.on_event(Ok(created));

        assert_eq!(inner.pending, Vec::<PathBuf>::new());
        assert_eq!(inner.attached, [dir]);
    }

    #[test]
    fn a_directory_created_while_its_ancestor_is_watched_is_attached_at_once() {
        let home = TestHome::new("late-watcher-at-once");
        let (root, dir) = (home.path().to_path_buf(), nested(&home));
        let made = dir.clone();
        let (mut inner, _rx) = recording(creating_when_watched(root, made));

        inner.add(&dir).unwrap();

        assert_eq!(inner.pending, Vec::<PathBuf>::new());
        assert_eq!(inner.attached, [dir]);
    }

    /// Settling a directory that already holds files reports each of them, which is what
    /// covers a file written before the watch landed.
    #[test]
    fn a_directory_that_appears_with_files_in_it_reports_them() {
        let home = TestHome::new("late-watcher-backfill");
        let dir = home.path().join("modules");
        let (mut inner, reports) = recording(|_| {});
        inner.pending.push(dir.clone());
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("clock.lua"), "-- mine").unwrap();

        inner.settle();

        let event = reports.try_recv().unwrap();
        assert!(event.kind.is_modify(), "{event:?}");
        assert_eq!(event.paths, vec![dir.join("clock.lua")]);
        assert_eq!(inner.pending, Vec::<PathBuf>::new());
    }
}
