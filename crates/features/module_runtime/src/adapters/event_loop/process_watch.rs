//! Releases what a module watches once its event loop is gone, however it ends.
use cranky_events::signals::{PositionWatch, ProcessWatch, SignalHub};
use cranky_primitives::ModuleId;
use std::sync::Arc;

/// Stops `module`'s watch of the top processes and of the playback positions when dropped, so a
/// module that is reloaded, removed or aborted while watching never keeps the samplers working.
pub(super) struct WatchRelease {
    hub: Arc<SignalHub>,
    module: ModuleId,
}

impl WatchRelease {
    /// A release of `module`'s watch on `hub`.
    pub(super) const fn new(hub: Arc<SignalHub>, module: ModuleId) -> Self {
        Self { hub, module }
    }
}

impl Drop for WatchRelease {
    fn drop(&mut self) {
        self.hub.watch_processes(self.module, ProcessWatch::Stop);
        self.hub.watch_positions(self.module, PositionWatch::Stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::Config;

    #[test]
    fn test_dropping_the_release_ends_the_watch() {
        let hub = Arc::new(SignalHub::new(Config::default()));
        let module = ModuleId::new(5);
        let other = ModuleId::new(6);
        hub.watch_processes(module, ProcessWatch::Start);
        hub.watch_processes(other, ProcessWatch::Start);
        drop(WatchRelease::new(hub.clone(), module));
        let watchers = hub.process_watchers_rx().borrow().clone();
        assert_eq!(watchers.into_iter().collect::<Vec<_>>(), [other]);
    }

    #[test]
    fn test_dropping_the_release_ends_the_position_watch() {
        let hub = Arc::new(SignalHub::new(Config::default()));
        let module = ModuleId::new(5);
        let other = ModuleId::new(6);
        hub.watch_positions(module, PositionWatch::Start);
        hub.watch_positions(other, PositionWatch::Start);
        drop(WatchRelease::new(hub.clone(), module));
        let watchers = hub.position_watchers_rx().borrow().clone();
        assert_eq!(watchers.into_iter().collect::<Vec<_>>(), [other]);
    }
}
