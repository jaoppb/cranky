//! Releases the processes a module watches once its event loop is gone, however it ends.
use cranky_events::signals::{ProcessWatch, SignalHub};
use cranky_primitives::ModuleId;
use std::sync::Arc;

/// Stops `module`'s watch of the top processes when dropped, so a module that is reloaded,
/// removed or aborted while watching never keeps the sampler listing processes.
pub(super) struct ProcessWatchRelease {
    hub: Arc<SignalHub>,
    module: ModuleId,
}

impl ProcessWatchRelease {
    /// A release of `module`'s watch on `hub`.
    pub(super) const fn new(hub: Arc<SignalHub>, module: ModuleId) -> Self {
        Self { hub, module }
    }
}

impl Drop for ProcessWatchRelease {
    fn drop(&mut self) {
        self.hub.watch_processes(self.module, ProcessWatch::Stop);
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
        drop(ProcessWatchRelease::new(hub.clone(), module));
        let watchers = hub.process_watchers_rx().borrow().clone();
        assert_eq!(watchers.into_iter().collect::<Vec<_>>(), [other]);
    }
}
