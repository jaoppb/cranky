//! The top processes, listed only while a module watches them, and the timing of that watch.
use cranky_config::domain::MetricsConfig;
use cranky_events::state::metrics::{ProcessInfo, ProcessLists};
use cranky_primitives::ModuleId;
use std::collections::HashSet;
use std::time::Duration;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
use tokio::sync::watch;

/// How long after listing the processes for the first time the sampler lists them again, as
/// sysinfo needs two readings at least this far apart to know a process's CPU load.
pub(super) const PRIMING_DELAY: Duration = Duration::from_millis(250);

/// Whether some module watches the top processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Watching {
    /// No module watches: processes are not listed.
    Idle,
    /// At least one module watches: processes are listed on every pass.
    Watched,
}

impl Watching {
    /// `Watched` when `watchers` holds any module.
    pub(super) fn from_watchers(watchers: &HashSet<ModuleId>) -> Self {
        if watchers.is_empty() {
            Self::Idle
        } else {
            Self::Watched
        }
    }

    /// Whether this is the moment watching starts, given what it was `before`.
    pub(super) fn starts_after(self, before: Self) -> bool {
        self == Self::Watched && before == Self::Idle
    }
}

/// The sysinfo reader of the running processes.
pub(super) struct ProcessReader {
    sys: System,
}

impl ProcessReader {
    /// A reader that has listed nothing yet, or why sysinfo cannot read this machine.
    pub(super) fn new() -> Result<Self, sysinfo::Error> {
        Ok(Self {
            sys: System::new()?,
        })
    }

    /// Reads every process's CPU load and memory; threads are left out, as listing them costs
    /// several times more.
    pub(super) fn refresh(&mut self) {
        let kind = ProcessRefreshKind::nothing()
            .with_cpu()
            .with_memory()
            .without_tasks();
        self.sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    }

    /// The top lists of what the last refresh read, or empty lists when nobody `watching`.
    pub(super) fn lists(&self, watching: Watching, config: &MetricsConfig) -> ProcessLists {
        let processes = self.sys.processes().values().map(process_info);
        top_processes(watching, config.process_limit().value(), processes)
    }
}

/// The id, name, CPU load and resident memory of `process`.
fn process_info(process: &sysinfo::Process) -> ProcessInfo {
    ProcessInfo::new(
        process.pid().as_u32(),
        process.name().to_string_lossy(),
        (process.cpu_usage(), process.memory()),
    )
}

/// The `limit` busiest processes of `processes` when somebody is `watching`; otherwise empty
/// lists, without reading `processes` at all.
pub(super) fn top_processes(
    watching: Watching,
    limit: usize,
    processes: impl IntoIterator<Item = ProcessInfo>,
) -> ProcessLists {
    match watching {
        Watching::Idle => ProcessLists::default(),
        Watching::Watched => ProcessLists::top(processes.into_iter().collect(), limit),
    }
}

/// Waits until `interval` has passed, or until watching starts after `before`, whichever is
/// first. A change that leaves the watching as it was does not cut the wait short.
pub(super) async fn wait_for_next_pass(
    interval: Duration,
    before: Watching,
    watchers: &mut watch::Receiver<HashSet<ModuleId>>,
) {
    let deadline = tokio::time::sleep(interval);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            () = &mut deadline => return,
            changed = watchers.changed() => {
                if changed.is_err() {
                    deadline.await;
                    return;
                }
                if Watching::from_watchers(&watchers.borrow_and_update()).starts_after(before) {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn busy() -> Vec<ProcessInfo> {
        vec![
            ProcessInfo::new(1, "idle", (0.0, 10)),
            ProcessInfo::new(2, "busy", (80.0, 20)),
        ]
    }

    #[test]
    fn test_idle_never_reads_the_processes() {
        let reads = Cell::new(0);
        let counted = busy().into_iter().inspect(|_| reads.set(reads.get() + 1));
        let lists = top_processes(Watching::Idle, 8, counted);
        assert_eq!(reads.get(), 0);
        assert_eq!(lists, ProcessLists::default());
    }

    #[test]
    fn test_watched_lists_only_the_limit() {
        let lists = top_processes(Watching::Watched, 1, busy());
        assert_eq!(lists.by_cpu().len(), 1);
        assert_eq!(lists.by_cpu().first().map(ProcessInfo::pid), Some(2));
    }

    #[test]
    fn test_watching_starts_only_from_idle_to_watched() {
        assert!(Watching::Watched.starts_after(Watching::Idle));
        assert!(!Watching::Watched.starts_after(Watching::Watched));
        assert!(!Watching::Idle.starts_after(Watching::Watched));
        assert_eq!(
            Watching::from_watchers(&HashSet::from([module(1)])),
            Watching::Watched
        );
        assert_eq!(Watching::from_watchers(&HashSet::new()), Watching::Idle);
    }

    #[test]
    fn test_a_real_refresh_lists_this_process() {
        let mut reader = ProcessReader::new().expect("sysinfo reads this machine");
        reader.refresh();
        let lists = reader.lists(Watching::Watched, &MetricsConfig::default());
        assert_ne!(lists.by_memory(), []);
        assert!(lists.by_memory().len() <= 8);
        let idle = reader.lists(Watching::Idle, &MetricsConfig::default());
        assert_eq!(idle.by_cpu(), []);
    }

    fn module(id: u32) -> ModuleId {
        ModuleId::new(id)
    }

    /// Sends `watchers` once the waiter has had a turn.
    async fn send_soon(sender: &watch::Sender<HashSet<ModuleId>>, watchers: HashSet<ModuleId>) {
        tokio::task::yield_now().await;
        sender.send(watchers).unwrap();
    }

    #[test]
    fn test_the_wait_ends_when_watching_starts() {
        cranky_test_utils::block_on(async {
            let (sender, mut receiver) = watch::channel(HashSet::new());
            let start = std::time::Instant::now();
            let waiter = wait_for_next_pass(Duration::from_secs(30), Watching::Idle, &mut receiver);
            tokio::join!(waiter, send_soon(&sender, HashSet::from([module(1)])));
            assert!(start.elapsed() < Duration::from_secs(10));
        });
    }

    #[test]
    fn test_a_change_that_keeps_watching_as_it_was_does_not_cut_the_wait() {
        cranky_test_utils::block_on(async {
            let (sender, mut receiver) = watch::channel(HashSet::from([module(1)]));
            let start = std::time::Instant::now();
            let waiter =
                wait_for_next_pass(Duration::from_millis(200), Watching::Watched, &mut receiver);
            tokio::join!(
                waiter,
                send_soon(&sender, HashSet::from([module(1), module(2)]))
            );
            assert!(start.elapsed() >= Duration::from_millis(150));
        });
    }
}
