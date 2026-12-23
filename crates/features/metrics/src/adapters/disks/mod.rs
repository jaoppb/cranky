//! The disk readings the sampler publishes. Each mount is queried on a blocking thread of its
//! own, so a sample never waits for a filesystem and a hung one hides only itself.
use super::mounts::SystemDisks;
use crate::ports::{DiskSource, Mount, MountListError};
use cranky_events::state::metrics::{DiskMetric, DiskName, DiskSpace, MemoryBytes, MountPoint};
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::mpsc;

#[cfg(test)]
pub(super) mod tests;

/// How long a mount query may run before it is overdue.
const QUERY_TIMEOUT: Duration = Duration::from_secs(2);

/// The mounts, their last readings and the queries still running.
///
/// Clones share all of it, and it
/// outlives the samplers that read it, so a restarted one starts no second query on a mount that
/// is still answering the first.
#[derive(Clone)]
pub struct DiskMonitor {
    source: Arc<dyn DiskSource>,
    table: Arc<Mutex<Table>>,
    timeout: Duration,
}

impl std::fmt::Debug for DiskMonitor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DiskMonitor")
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl DiskMonitor {
    /// A monitor of the disks of `source` that has listed and queried nothing yet.
    #[must_use]
    pub fn new(source: Arc<dyn DiskSource>) -> Self {
        Self {
            source,
            table: Arc::default(),
            timeout: QUERY_TIMEOUT,
        }
    }

    /// A monitor of the disks of this machine.
    #[must_use]
    pub fn system() -> Self {
        Self::new(Arc::new(SystemDisks))
    }

    /// This monitor with queries overdue after `timeout`.
    #[cfg(test)]
    pub(super) const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Forgets every reading, including those of queries still running, for a sampler that
    /// starts and must publish nothing read before it.
    pub(super) fn restart(&self) {
        self.table().restart();
    }

    /// Lists the mounts and starts a query on each one that has none running. Must be called
    /// inside a Tokio runtime.
    pub(super) fn poll(&self) -> Settled {
        let listed = self.source.mounts();
        let due = self.table().relist(listed);
        let (settled, waiting) = mpsc::channel(1);
        for mount in due {
            drop(tokio::spawn(self.clone().query(mount, settled.clone())));
        }
        Settled(waiting)
    }

    /// The latest reading of each listed mount, leaving out those that have none yet.
    pub(super) fn readings(&self) -> Vec<DiskMetric> {
        self.table().readings()
    }

    /// Queries the space of `mount`, holding `settled` until the query ends or is overdue.
    async fn query(self, mount: Mount, settled: mpsc::Sender<Infallible>) {
        let source = Arc::clone(&self.source);
        let asked = mount.clone();
        let mut query = tokio::task::spawn_blocking(move || source.space(&asked));
        let answer = if let Ok(space) = tokio::time::timeout(self.timeout, &mut query).await {
            Answer::new(space.ok().flatten(), Timing::InTime)
        } else {
            self.table().overdue(&mount);
            drop(settled);
            Answer::new(query.await.ok().flatten(), Timing::Late)
        };
        self.table().complete(&mount, answer);
    }

    fn table(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The queries one poll started.
pub(super) struct Settled(mpsc::Receiver<Infallible>);

impl Settled {
    /// Waits until every one of them has ended or is overdue.
    pub(super) async fn wait(mut self) {
        // Nothing is ever sent: the channel closes once every query has let go of its sender.
        let _closed = self.0.recv().await;
    }
}

/// Whether a query ended before it was overdue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Timing {
    InTime,
    Late,
}

/// What a query that ended found.
#[derive(Clone, Copy)]
struct Answer {
    space: Option<DiskSpace>,
    timing: Timing,
}

impl Answer {
    const fn new(space: Option<DiskSpace>, timing: Timing) -> Self {
        Self { space, timing }
    }
}

/// The query of a mount, at most one running at a time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Query {
    /// None is running.
    #[default]
    Idle,
    /// Running, and its reading is wanted.
    Running,
    /// Running since before the sampler restarted or the mount left the list: its reading is
    /// discarded.
    Stale,
    /// Stale, and its mount is not listed.
    Unlisted,
}

/// Whether a mount's slowness has been logged since its last query that ended in time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Warning {
    #[default]
    Due,
    Logged,
}

/// What is remembered of one mount.
#[derive(Debug, Default)]
struct Slot {
    reading: Option<DiskSpace>,
    query: Query,
    warning: Warning,
}

impl Slot {
    /// Drops the reading, and marks a running query's one to be discarded.
    fn outdate(&mut self) {
        self.reading = None;
        if self.query == Query::Running {
            self.query = Query::Stale;
        }
    }

    /// Drops what was read and logged of a mount that left the list, keeping only that its
    /// query is still running, and says whether one is.
    fn unlist(&mut self) -> bool {
        self.reading = None;
        self.warning = Warning::Due;
        if self.query != Query::Idle {
            self.query = Query::Unlisted;
        }
        self.query != Query::Idle
    }

    /// Marks a query as started when none is running, and says whether it did.
    fn claim(&mut self) -> bool {
        match self.query {
            Query::Idle => self.query = Query::Running,
            Query::Unlisted => self.query = Query::Stale,
            Query::Running | Query::Stale => return false,
        }
        self.query == Query::Running
    }

    /// Takes in the answer of the running query. A query that failed keeps the last reading,
    /// or reads no space when there is none.
    fn finish(&mut self, answer: &Answer) {
        if self.query == Query::Running {
            self.reading = answer.space.or(self.reading).or_else(|| Some(no_space()));
        }
        if answer.timing == Timing::InTime {
            self.warning = Warning::Due;
        }
        self.query = Query::Idle;
    }
}

const fn no_space() -> DiskSpace {
    let none = MemoryBytes::new(0);
    DiskSpace::new(none, none, none)
}

/// Whether the latest listing worked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Listing {
    #[default]
    Readable,
    Unreadable,
}

/// The listed mounts, in their order, and what is remembered of each.
#[derive(Debug, Default)]
struct Table {
    listed: Vec<Mount>,
    slots: HashMap<Mount, Slot>,
    listing: Listing,
}

impl Table {
    fn restart(&mut self) {
        self.listed.clear();
        self.slots.values_mut().for_each(Slot::outdate);
    }

    /// Takes in a listing and returns the mounts to query. A listing that failed reports no
    /// disk and keeps what is remembered.
    fn relist(&mut self, listed: Result<Vec<Mount>, MountListError>) -> Vec<Mount> {
        let mounts = match listed {
            Ok(mounts) => mounts,
            Err(error) => return self.unreadable(&error),
        };
        self.listing = Listing::Readable;
        self.forget_unlisted(&mounts);
        let due = self.claim(&mounts);
        self.listed = mounts;
        due
    }

    fn unreadable(&mut self, error: &MountListError) -> Vec<Mount> {
        if self.listing == Listing::Readable {
            log_unreadable(error);
        }
        self.listing = Listing::Unreadable;
        self.listed.clear();
        Vec::new()
    }

    fn forget_unlisted(&mut self, mounts: &[Mount]) {
        let listed: HashSet<&Mount> = mounts.iter().collect();
        self.slots
            .retain(|mount, slot| listed.contains(mount) || slot.unlist());
    }

    /// The mounts of `mounts` that have no query running, now marked as running one.
    fn claim(&mut self, mounts: &[Mount]) -> Vec<Mount> {
        mounts
            .iter()
            .filter(|&mount| self.slots.entry(mount.clone()).or_default().claim())
            .cloned()
            .collect()
    }

    fn overdue(&mut self, mount: &Mount) {
        let Some(slot) = self.slots.get_mut(mount) else {
            return;
        };
        if slot.query != Query::Unlisted && slot.warning == Warning::Due {
            slot.warning = Warning::Logged;
            log_overdue(mount);
        }
    }

    fn complete(&mut self, mount: &Mount, answer: Answer) {
        let Some(slot) = self.slots.get_mut(mount) else {
            return;
        };
        let unlisted = slot.query == Query::Unlisted;
        slot.finish(&answer);
        if unlisted {
            self.slots.remove(mount);
        }
    }

    fn readings(&self) -> Vec<DiskMetric> {
        self.listed
            .iter()
            .filter_map(|mount| Some(disk_metric(mount, self.slots.get(mount)?.reading?)))
            .collect()
    }
}

/// `mount` under its device name, with the space it was read to have.
fn disk_metric(mount: &Mount, space: DiskSpace) -> DiskMetric {
    DiskMetric::new(
        DiskName::new(mount.device()),
        MountPoint::new(mount.mount_point()),
        space,
    )
}

/// Logs a mount whose query is overdue; it is out of line to keep its caller under
/// `cognitive_complexity`.
fn log_overdue(mount: &Mount) {
    let mount_point = mount.mount_point();
    tracing::warn!(target: "metrics", mount_point, "mount is slow to report its space");
}

/// Logs that the mounts cannot be listed; it is out of line to keep its caller under
/// `cognitive_complexity`.
fn log_unreadable(error: &MountListError) {
    tracing::warn!(target: "metrics", %error, "cannot list the mounts; no disk is reported");
}
