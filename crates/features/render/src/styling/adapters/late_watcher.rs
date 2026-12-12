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
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

/// A watcher whose [`watch`](Watcher::watch) accepts a directory that does not exist yet.
///
/// Only the files directly inside a watched directory are reported, as with a non-recursive
/// watch, never what happens next to it in an ancestor that is watched on its behalf. When a
/// directory appears after the watch was asked for, every file already in it is reported once as
/// modified, since it may have been written before the watch landed.
pub struct LateWatcher {
    inner: Arc<Mutex<Inner>>,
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
        let inner = Arc::new(Mutex::new(Inner::new(watcher, Box::new(handler))));
        spawn_pump(event_rx, Arc::downgrade(&inner)).map_err(notify::Error::io)?;
        Ok(Self { inner })
    }

    /// Watches the files directly inside `path` now, or as soon as it exists; the
    /// `recursive_mode` is ignored, the watch is never recursive.
    fn watch(&mut self, path: &Path, _recursive_mode: RecursiveMode) -> notify::Result<()> {
        lock(&self.inner).add(path)
    }

    fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        lock(&self.inner).remove(path)
    }

    fn kind() -> WatcherKind {
        RecommendedWatcher::kind()
    }
}

/// The state behind a [`LateWatcher`], shared with the thread that settles pending directories.
struct Inner {
    watcher: RecommendedWatcher,
    handler: Box<dyn EventHandler>,
    /// Directories asked for that do not exist yet.
    pending: Vec<PathBuf>,
    /// Directories being watched.
    attached: Vec<PathBuf>,
    /// Ancestors watched on behalf of the pending directories.
    ancestors: Vec<PathBuf>,
}

impl Inner {
    const fn new(watcher: RecommendedWatcher, handler: Box<dyn EventHandler>) -> Self {
        Self {
            watcher,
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
        self.watcher.unwatch(dir)
    }

    fn attach(&mut self, dir: &Path) -> notify::Result<()> {
        self.watcher.watch(dir, RecursiveMode::NonRecursive)?;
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
        if !dir.is_dir() {
            self.watch_nearest_ancestor(dir);
        }
        // Checked again after the ancestor is watched: a directory created in between raises no
        // event for the ancestor watch to deliver.
        if !dir.is_dir() {
            return Err(notify::Error::path_not_found());
        }
        self.attach(dir)?;
        self.report_existing_files(dir);
        Ok(())
    }

    fn watch_nearest_ancestor(&mut self, dir: &Path) {
        let Some(ancestor) = dir.ancestors().skip(1).find(|candidate| candidate.is_dir()) else {
            return;
        };
        if self.ancestors.iter().any(|watched| watched == ancestor) {
            return;
        }
        if self
            .watcher
            .watch(ancestor, RecursiveMode::NonRecursive)
            .is_ok()
        {
            self.ancestors.push(ancestor.to_path_buf());
        }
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

fn lock(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hands each event of the watcher to its [`Inner`] until the watcher is dropped.
///
/// Settling cannot happen in the `notify` callback itself: adding a watch from the thread that
/// delivers events waits on that same thread.
fn spawn_pump(
    event_rx: mpsc::Receiver<notify::Result<Event>>,
    inner: Weak<Mutex<Inner>>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("late-watcher".into())
        .spawn(move || pump(&event_rx, &inner))
        .map(drop)
}

/// Settles on each event received until the watcher, or its sender, is gone.
fn pump(event_rx: &mpsc::Receiver<notify::Result<Event>>, inner: &Weak<Mutex<Inner>>) {
    while let Ok(result) = event_rx.recv() {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        lock(&inner).on_event(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::TestHome;
    use std::time::Duration;

    type Reports = mpsc::Receiver<Event>;

    /// A watcher over `dirs` and the events it reports.
    fn watch(dirs: &[&Path]) -> (LateWatcher, Reports) {
        let (tx, rx) = mpsc::channel();
        let mut watcher = LateWatcher::new(
            move |result: notify::Result<Event>| {
                let _ = result.map(|event| tx.send(event));
            },
            Config::default(),
        )
        .unwrap();
        for dir in dirs {
            watcher.watch(dir, RecursiveMode::NonRecursive).unwrap();
        }
        (watcher, rx)
    }

    /// Every path reported until nothing arrives for `wait`.
    fn reported(rx: &Reports, wait: Duration) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        while let Ok(event) = rx.recv_timeout(wait) {
            paths.extend(event.paths);
        }
        paths
    }

    /// Waits until `file` is reported, writing it again every 200 ms so a write that lands
    /// before the watch does is not the only chance.
    fn written_is_reported(rx: &Reports, file: &Path) -> bool {
        (0..25).any(|round| {
            std::fs::write(file, format!("round {round}")).unwrap();
            reported(rx, Duration::from_millis(200)).contains(&file.to_path_buf())
        })
    }

    #[test]
    fn a_directory_created_after_the_watch_is_watched() {
        let home = TestHome::new("late-watcher-child");
        let dir = home.path().join("modules");
        let (_watcher, rx) = watch(&[&dir]);

        std::fs::create_dir(&dir).unwrap();

        assert!(written_is_reported(&rx, &dir.join("clock.lua")));
    }

    #[test]
    fn a_directory_whose_parents_are_missing_is_watched_once_they_all_exist() {
        let home = TestHome::new("late-watcher-nested");
        let dir = home.path().join("config/cranky/styles");
        let (_watcher, rx) = watch(&[&dir]);

        std::fs::create_dir(home.path().join("config")).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        std::fs::create_dir(home.path().join("config/cranky")).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        std::fs::create_dir(&dir).unwrap();

        assert!(written_is_reported(&rx, &dir.join("clock.css")));
    }

    #[test]
    fn what_happens_beside_a_pending_directory_is_not_reported() {
        let home = TestHome::new("late-watcher-sibling");
        let dir = home.path().join("modules");
        let (_watcher, rx) = watch(&[&dir]);

        std::fs::write(home.path().join("config.toml"), "edited").unwrap();

        assert_eq!(
            reported(&rx, Duration::from_millis(500)),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn a_directory_that_exists_is_watched_without_reporting_its_files() {
        let home = TestHome::new("late-watcher-existing");
        let dir = home.path().join("modules");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("clock.lua"), "-- before").unwrap();
        let (_watcher, rx) = watch(&[&dir]);

        assert_eq!(
            reported(&rx, Duration::from_millis(500)),
            Vec::<PathBuf>::new()
        );
        assert!(written_is_reported(&rx, &dir.join("clock.lua")));
    }

    /// Settling a directory that already holds files reports each of them, which is what
    /// covers a file written before the watch landed.
    #[test]
    fn a_directory_that_appears_with_files_in_it_reports_them() {
        let home = TestHome::new("late-watcher-backfill");
        let dir = home.path().join("modules");
        let (reports_tx, reports) = mpsc::channel();
        let watcher = RecommendedWatcher::new(|_: notify::Result<Event>| {}, Config::default());
        let mut inner = Inner::new(
            watcher.unwrap(),
            Box::new(move |result: notify::Result<Event>| {
                let _ = result.map(|event| reports_tx.send(event));
            }),
        );
        inner.pending.push(dir.clone());
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("clock.lua"), "-- mine").unwrap();

        inner.settle();

        let event = reports.try_recv().unwrap();
        assert!(event.kind.is_modify(), "{event:?}");
        assert_eq!(event.paths, vec![dir.join("clock.lua")]);
        assert_eq!(inner.pending, Vec::<PathBuf>::new());
    }

    #[test]
    fn an_unwatched_directory_is_no_longer_reported() {
        let home = TestHome::new("late-watcher-unwatch");
        let dir = home.path().join("modules");
        std::fs::create_dir(&dir).unwrap();
        let (mut watcher, rx) = watch(&[&dir]);

        watcher.unwatch(&dir).unwrap();
        std::fs::write(dir.join("clock.lua"), "-- after").unwrap();

        assert_eq!(
            reported(&rx, Duration::from_millis(500)),
            Vec::<PathBuf>::new()
        );
    }
}
