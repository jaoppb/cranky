//! Which modules watch the top processes or the playback positions, so the sampler and the
//! position poller work only while one does.
use cranky_primitives::ModuleId;
use std::collections::HashSet;
use tokio::sync::watch;

/// The modules that asked for something to be sampled, as a watch channel the sampler follows.
#[derive(Debug)]
pub(super) struct Demand {
    watchers: watch::Sender<HashSet<ModuleId>>,
}

impl Demand {
    /// No module watching.
    pub(super) fn new() -> Self {
        Self {
            watchers: watch::channel(HashSet::new()).0,
        }
    }

    /// Records that `module` wants the sampling; a repeat of what is already recorded wakes
    /// nobody.
    pub(super) fn start(&self, module: ModuleId) {
        self.watchers
            .send_if_modified(|watchers| watchers.insert(module));
    }

    /// Records that `module` no longer wants it; a repeat wakes nobody.
    pub(super) fn stop(&self, module: ModuleId) {
        self.watchers
            .send_if_modified(|watchers| watchers.remove(&module));
    }

    /// A receiver of the modules that want the sampling.
    pub(super) fn subscribe(&self) -> watch::Receiver<HashSet<ModuleId>> {
        self.watchers.subscribe()
    }
}

/// Whether a module watches the top processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessWatch {
    /// The module wants the process lists sampled.
    Start,
    /// The module no longer needs them.
    Stop,
}

impl From<bool> for ProcessWatch {
    /// `Start` for a script's `true`, `Stop` for its `false`.
    fn from(watching: bool) -> Self {
        if watching { Self::Start } else { Self::Stop }
    }
}

/// Whether a module wants the playback positions of the media players polled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionWatch {
    /// The module wants positions polled.
    Start,
    /// The module no longer needs them.
    Stop,
}

impl From<bool> for PositionWatch {
    /// `Start` for a script's `true`, `Stop` for its `false`.
    fn from(watching: bool) -> Self {
        if watching { Self::Start } else { Self::Stop }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_demand_lasts_until_every_watcher_stops() {
        let demand = Demand::new();
        let receiver = demand.subscribe();
        let (first, second) = (ModuleId::new(1), ModuleId::new(2));
        demand.start(first);
        demand.start(second);
        demand.stop(first);
        assert!(!receiver.borrow().is_empty());
        demand.stop(second);
        assert!(receiver.borrow().is_empty());
    }

    #[test]
    fn test_repeating_a_request_does_not_wake_the_sampler() {
        let demand = Demand::new();
        let mut receiver = demand.subscribe();
        let module = ModuleId::new(1);
        demand.start(module);
        assert!(receiver.has_changed().unwrap());
        receiver.mark_unchanged();
        demand.start(module);
        demand.stop(ModuleId::new(9));
        assert!(!receiver.has_changed().unwrap());
    }

    #[test]
    fn test_a_position_watch_follows_a_script_bool() {
        assert_eq!(PositionWatch::from(true), PositionWatch::Start);
        assert_eq!(PositionWatch::from(false), PositionWatch::Stop);
    }
}
