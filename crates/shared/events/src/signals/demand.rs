//! Which modules are watching the top processes, so the sampler lists them only while one is.
use cranky_primitives::ModuleId;
use std::collections::HashSet;
use tokio::sync::watch;

/// The modules that asked to watch processes, as a watch channel the sampler follows.
#[derive(Debug)]
pub(super) struct ProcessDemand {
    watchers: watch::Sender<HashSet<ModuleId>>,
}

impl ProcessDemand {
    /// No module watching.
    pub(super) fn new() -> Self {
        Self {
            watchers: watch::channel(HashSet::new()).0,
        }
    }

    /// Records that `module` watches (or stops watching) processes; a repeat of what is already
    /// recorded wakes nobody.
    pub(super) fn set(&self, module: ModuleId, watching: ProcessWatch) {
        self.watchers.send_if_modified(|watchers| match watching {
            ProcessWatch::Start => watchers.insert(module),
            ProcessWatch::Stop => watchers.remove(&module),
        });
    }

    /// A receiver of the modules watching processes.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_demand_lasts_until_every_watcher_stops() {
        let demand = ProcessDemand::new();
        let receiver = demand.subscribe();
        let (first, second) = (ModuleId::new(1), ModuleId::new(2));
        demand.set(first, ProcessWatch::Start);
        demand.set(second, ProcessWatch::Start);
        demand.set(first, ProcessWatch::Stop);
        assert!(!receiver.borrow().is_empty());
        demand.set(second, ProcessWatch::Stop);
        assert!(receiver.borrow().is_empty());
    }

    #[test]
    fn test_repeating_a_request_does_not_wake_the_sampler() {
        let demand = ProcessDemand::new();
        let mut receiver = demand.subscribe();
        let module = ModuleId::new(1);
        demand.set(module, ProcessWatch::Start);
        assert!(receiver.has_changed().unwrap());
        receiver.mark_unchanged();
        demand.set(module, ProcessWatch::Start);
        demand.set(ModuleId::new(9), ProcessWatch::Stop);
        assert!(!receiver.has_changed().unwrap());
    }
}
