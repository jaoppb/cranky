//! Wakes the service when a backlight changes behind its back, such as by a brightness key.
use std::sync::Arc;

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::Notify;

use super::SysfsBacklights;

/// Watches the `brightness` file of each backlight and notifies when one is written.
///
/// Dropping it stops the watch. The kernel does not tell every driver's change this way, so the
/// service also reads on a timer.
#[derive(Debug)]
pub struct LevelWatcher {
    _watcher: RecommendedWatcher,
}

impl LevelWatcher {
    /// Starts watching the backlights `sysfs` lists now, waking `changed` on each write; `None`
    /// when the watch cannot be set up.
    #[must_use]
    pub fn start(sysfs: &SysfsBacklights, changed: Arc<Notify>) -> Option<Self> {
        let mut watcher = waking(changed)?;
        watch_each(&mut watcher, sysfs.level_files());
        Some(Self { _watcher: watcher })
    }
}

/// A watcher that wakes `changed` on every event, or `None` when the system offers none.
fn waking(changed: Arc<Notify>) -> Option<RecommendedWatcher> {
    notify::recommended_watcher(move |_event| changed.notify_one()).ok()
}

/// Watches each of `files`, logging the ones that cannot be.
fn watch_each(watcher: &mut RecommendedWatcher, files: Vec<std::path::PathBuf>) {
    for file in files {
        if let Err(error) = watcher.watch(&file, RecursiveMode::NonRecursive) {
            log_watch_failed(&file, &error);
        }
    }
}

/// Logs that the level file `file` cannot be watched, so changes to it are only found by the
/// timer.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_watch_failed(file: &std::path::Path, error: &notify::Error) {
    tracing::warn!("Cannot watch {}: {error}", file.display());
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::block_on;
    use std::time::Duration;

    #[test]
    fn test_a_write_to_a_watched_level_file_wakes_the_notify() {
        let home = cranky_test_utils::TestHome::new("brightness-watch");
        let device = home.path().join("class/backlight/bl");
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("brightness"), "1").unwrap();
        let sysfs = SysfsBacklights::new(home.path().join("class/backlight"), home.path());
        let changed = Arc::new(Notify::new());
        let _watcher = LevelWatcher::start(&sysfs, changed.clone()).expect("a watcher");
        std::fs::write(device.join("brightness"), "2").unwrap();
        let wait = async { tokio::time::timeout(Duration::from_secs(5), changed.notified()).await };
        let woken = block_on(wait);
        assert!(woken.is_ok(), "the write did not wake the notify");
    }
}
