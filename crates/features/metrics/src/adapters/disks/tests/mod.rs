use super::*;
use std::sync::Condvar;

mod sampler;

/// How a fake mount answers its space query.
#[derive(Debug, Clone, Copy)]
pub(in crate::adapters) enum Behaviour {
    /// Answers at once with this total.
    Answer(u64),
    /// Fails at once.
    Fail,
    /// Answers only once another behaviour is set.
    Hang,
    /// Answers with this total after a delay.
    Slow(Duration, u64),
}

#[derive(Debug, Default)]
struct State {
    mounts: Vec<(Mount, Behaviour)>,
    unreadable: Option<()>,
    listings: usize,
    queries: HashMap<String, usize>,
}

/// Disks that answer as each test tells them to.
#[derive(Debug, Default)]
pub(in crate::adapters) struct FakeDisks {
    state: Mutex<State>,
    changed: Condvar,
}

fn mount(path: &str) -> Mount {
    Mount::new(format!("dev{path}"), path, "ext4")
}

impl FakeDisks {
    pub(in crate::adapters) fn new(mounts: &[(&str, Behaviour)]) -> Arc<Self> {
        let disks = Arc::new(Self::default());
        for &(path, behaviour) in mounts {
            disks.set(path, behaviour);
        }
        disks
    }

    /// Makes `path` answer with `behaviour`, mounting it when it is not yet.
    pub(in crate::adapters) fn set(&self, path: &str, behaviour: Behaviour) {
        let mut state = self.state.lock().unwrap();
        let found = state
            .mounts
            .iter_mut()
            .find(|(mounted, _)| mounted.mount_point() == path);
        match found {
            Some(entry) => entry.1 = behaviour,
            None => state.mounts.push((mount(path), behaviour)),
        }
        drop(state);
        self.changed.notify_all();
    }

    fn unmount(&self, path: &str) {
        let mut state = self.state.lock().unwrap();
        state
            .mounts
            .retain(|(mounted, _)| mounted.mount_point() != path);
    }

    pub(in crate::adapters) fn listings(&self) -> usize {
        self.state.lock().unwrap().listings
    }

    pub(in crate::adapters) fn queries(&self, path: &str) -> usize {
        let state = self.state.lock().unwrap();
        state.queries.get(path).copied().unwrap_or_default()
    }

    fn behaviour(state: &State, mount: &Mount) -> Behaviour {
        let found = state.mounts.iter().find(|(mounted, _)| mounted == mount);
        found.map_or(Behaviour::Fail, |entry| entry.1)
    }
}

/// The space of a fake disk of `total` bytes, a quarter of it used.
fn space(total: u64) -> DiskSpace {
    let used = total / 4;
    DiskSpace::new(
        MemoryBytes::new(total),
        MemoryBytes::new(total.saturating_sub(used)),
        MemoryBytes::new(used),
    )
}

impl DiskSource for FakeDisks {
    fn mounts(&self) -> Result<Vec<Mount>, MountListError> {
        let (unreadable, mounts) = self.list();
        if unreadable {
            return Err(std::io::Error::other("no table").into());
        }
        Ok(mounts)
    }

    fn space(&self, mount: &Mount) -> Option<DiskSpace> {
        match self.answer(mount) {
            Behaviour::Answer(total) => Some(space(total)),
            Behaviour::Slow(delay, total) => {
                std::thread::sleep(delay);
                Some(space(total))
            }
            Behaviour::Fail | Behaviour::Hang => None,
        }
    }
}

impl FakeDisks {
    /// Counts a listing and returns whether it is to fail, and the mounts.
    fn list(&self) -> (bool, Vec<Mount>) {
        let mut state = self.state.lock().unwrap();
        state.listings = state.listings.saturating_add(1);
        let mounts = state.mounts.iter().map(|(mounted, _)| mounted.clone());
        (state.unreadable.is_some(), mounts.collect())
    }

    /// Counts a query of `mount`.
    fn count(&self, mount: &Mount) {
        let path = mount.mount_point().to_owned();
        let queries = &mut self.state.lock().unwrap().queries;
        let count = queries.entry(path).or_default();
        *count = count.saturating_add(1);
    }

    /// Counts a query of `mount` and returns how it behaves once it no longer hangs. A hang
    /// gives up after a while so a failing test ends instead of hanging the run.
    fn answer(&self, mount: &Mount) -> Behaviour {
        self.count(mount);
        let limit = Duration::from_secs(10);
        let hangs = |state: &mut State| matches!(Self::behaviour(state, mount), Behaviour::Hang);
        let waited = self
            .changed
            .wait_timeout_while(self.state.lock().unwrap(), limit, hangs);
        Self::behaviour(&waited.unwrap().0, mount)
    }
}

/// A timeout in milliseconds that a mount answering at once stays well within on a loaded
/// machine.
pub(super) const OVERDUE: u64 = 500;

/// A monitor of `disks` whose queries are overdue after `timeout_ms`.
pub(in crate::adapters) fn monitor(disks: &Arc<FakeDisks>, timeout_ms: u64) -> DiskMonitor {
    DiskMonitor::new(disks.clone()).with_timeout(Duration::from_millis(timeout_ms))
}

/// Polls `monitor`, waits for its queries to end or be overdue, and returns the
/// `(mount point, total bytes)` it then reads.
async fn round(monitor: &DiskMonitor) -> Vec<(String, u64)> {
    monitor.poll().wait().await;
    totals(monitor)
}

fn totals(monitor: &DiskMonitor) -> Vec<(String, u64)> {
    monitor
        .readings()
        .iter()
        .map(|disk| {
            let json = serde_json::to_value(disk).unwrap();
            let path = disk.mount_point().as_str().to_owned();
            (path, json["total_bytes"].as_u64().unwrap())
        })
        .collect()
}

fn read(expected: &[(&str, u64)]) -> Vec<(String, u64)> {
    expected
        .iter()
        .map(|&(path, total)| (path.to_owned(), total))
        .collect()
}

/// Waits until only `running` queries of `monitor` have not been taken in.
pub(super) async fn settle(monitor: &DiskMonitor, running: usize) {
    let reached = async {
        while in_flight(monitor) != running {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let waited = tokio::time::timeout(Duration::from_secs(5), reached).await;
    assert!(waited.is_ok(), "{} still running", in_flight(monitor));
}

fn in_flight(monitor: &DiskMonitor) -> usize {
    let busy = |slot: &&Slot| slot.query != Query::Idle;
    monitor.table().slots.values().filter(busy).count()
}

#[test]
fn test_a_hanging_mount_is_left_out_while_the_others_are_read() {
    cranky_test_utils::block_on(async {
        let disks = FakeDisks::new(&[
            ("/a", Behaviour::Answer(100)),
            ("/hung", Behaviour::Hang),
            ("/b", Behaviour::Answer(200)),
        ]);

        let monitor = monitor(&disks, OVERDUE);

        assert_eq!(round(&monitor).await, read(&[("/a", 100), ("/b", 200)]));
        disks.set("/hung", Behaviour::Fail);
    });
}

#[test]
fn test_readings_keep_the_listing_order_and_the_device_name() {
    cranky_test_utils::block_on(async {
        let slow = Behaviour::Slow(Duration::from_millis(30), 1);
        let disks = FakeDisks::new(&[("/z", slow), ("/a", Behaviour::Answer(2))]);
        let monitor = monitor(&disks, 5000);

        assert_eq!(round(&monitor).await, read(&[("/z", 1), ("/a", 2)]));
        let names: Vec<_> = monitor.readings();
        assert_eq!(names[0].name().as_str(), "dev/z");
    });
}

#[test]
fn test_an_overdue_mount_keeps_its_reading_and_is_current_again_once_it_answers() {
    cranky_test_utils::block_on(async {
        let disks = FakeDisks::new(&[("/a", Behaviour::Answer(100))]);
        let monitor = monitor(&disks, OVERDUE);
        round(&monitor).await;

        disks.set("/a", Behaviour::Hang);
        assert_eq!(round(&monitor).await, read(&[("/a", 100)]));
        assert_eq!(round(&monitor).await, read(&[("/a", 100)]));
        assert_eq!(disks.queries("/a"), 2, "one query in flight");

        disks.set("/a", Behaviour::Answer(300));
        settle(&monitor, 0).await;
        assert_eq!(totals(&monitor), read(&[("/a", 300)]));
        round(&monitor).await;
        assert_eq!(disks.queries("/a"), 3);
    });
}

#[test]
fn test_a_failed_query_keeps_the_last_reading_or_reads_no_space() {
    cranky_test_utils::block_on(async {
        let disks = FakeDisks::new(&[("/a", Behaviour::Answer(100)), ("/bad", Behaviour::Fail)]);
        let monitor = monitor(&disks, 5000);
        assert_eq!(round(&monitor).await, read(&[("/a", 100), ("/bad", 0)]));

        disks.set("/a", Behaviour::Fail);

        assert_eq!(round(&monitor).await, read(&[("/a", 100), ("/bad", 0)]));
    });
}

/// The warnings logged while `rounds` rounds of each behaviour in turn run on one mount.
fn warnings(behaviours: &[Behaviour]) -> usize {
    let logs = cranky_test_utils::capture_logs(|| {
        cranky_test_utils::block_on(run_rounds(behaviours));
    });
    logs.matches("mount is slow to report its space").count()
}

async fn run_rounds(behaviours: &[Behaviour]) {
    let disks = FakeDisks::new(&[("/a", Behaviour::Fail)]);
    let monitor = monitor(&disks, OVERDUE);
    for &behaviour in behaviours {
        disks.set("/a", behaviour);
        monitor.poll().wait().await;
        settle(&monitor, 0).await;
    }
}

#[test]
fn test_an_always_slow_mount_warns_once_until_it_answers_in_time() {
    let slow = Behaviour::Slow(Duration::from_millis(OVERDUE.saturating_mul(2)), 1);
    let fast = Behaviour::Answer(1);

    assert_eq!(warnings(&[fast, fast]), 0);
    assert_eq!(warnings(&[slow, slow, slow]), 1);
    assert_eq!(warnings(&[slow, fast, slow, slow]), 2);
}

#[test]
fn test_a_restart_discards_the_readings_and_those_of_running_queries() {
    cranky_test_utils::block_on(async {
        let disks = FakeDisks::new(&[("/a", Behaviour::Answer(1)), ("/b", Behaviour::Hang)]);
        let monitor = monitor(&disks, OVERDUE);
        round(&monitor).await;

        monitor.restart();
        assert_eq!(totals(&monitor), read(&[]));
        assert_eq!(round(&monitor).await, read(&[("/a", 1)]));
        assert_eq!(disks.queries("/b"), 1, "still the query from before");

        disks.set("/b", Behaviour::Answer(9));
        settle(&monitor, 0).await;
        assert_eq!(
            totals(&monitor),
            read(&[("/a", 1)]),
            "from before the restart"
        );
        assert_eq!(round(&monitor).await, read(&[("/a", 1), ("/b", 9)]));
    });
}

#[test]
fn test_a_query_released_while_no_sampler_runs_is_not_published() {
    cranky_test_utils::block_on(async {
        let disks = FakeDisks::new(&[("/a", Behaviour::Hang)]);
        let monitor = monitor(&disks, OVERDUE);
        round(&monitor).await;

        disks.set("/a", Behaviour::Answer(9));
        settle(&monitor, 0).await;
        monitor.restart();

        assert_eq!(totals(&monitor), read(&[]));
    });
}

#[test]
fn test_a_remount_forgets_the_reading_and_never_stacks_a_second_query() {
    cranky_test_utils::block_on(async {
        let disks = FakeDisks::new(&[("/a", Behaviour::Answer(1))]);
        let monitor = monitor(&disks, OVERDUE);
        round(&monitor).await;
        disks.set("/a", Behaviour::Hang);
        round(&monitor).await;

        disks.unmount("/a");
        assert_eq!(round(&monitor).await, read(&[]));
        disks.set("/a", Behaviour::Hang);
        assert_eq!(round(&monitor).await, read(&[]));
        assert_eq!(disks.queries("/a"), 2);

        disks.set("/a", Behaviour::Answer(7));
        settle(&monitor, 0).await;
        assert_eq!(totals(&monitor), read(&[]), "read before the remount");
        assert_eq!(round(&monitor).await, read(&[("/a", 7)]));
    });
}

#[test]
fn test_an_unmounted_mount_is_forgotten_once_its_query_ends() {
    cranky_test_utils::block_on(async {
        let disks = FakeDisks::new(&[("/a", Behaviour::Hang), ("/b", Behaviour::Answer(1))]);
        let monitor = monitor(&disks, OVERDUE);
        round(&monitor).await;

        disks.unmount("/a");
        disks.unmount("/b");
        round(&monitor).await;
        assert_eq!(monitor.table().slots.len(), 1, "only the running query");

        disks.set("/a", Behaviour::Fail);
        disks.unmount("/a");
        settle(&monitor, 0).await;
        assert_eq!(monitor.table().slots.len(), 0);
    });
}

async fn list_unreadable_then_readable() {
    let disks = FakeDisks::new(&[("/a", Behaviour::Answer(1))]);
    let monitor = monitor(&disks, 5000);
    for unreadable in [None, Some(()), Some(()), None, Some(())] {
        disks.state.lock().unwrap().unreadable = unreadable;
        let expected = if unreadable.is_some() {
            read(&[])
        } else {
            read(&[("/a", 1)])
        };
        assert_eq!(round(&monitor).await, expected);
    }
}

#[test]
fn test_an_unreadable_listing_reports_no_disk_and_warns_once_each_time_it_starts() {
    let logs = cranky_test_utils::capture_logs(|| {
        cranky_test_utils::block_on(list_unreadable_then_readable());
    });

    assert_eq!(logs.matches("cannot list the mounts").count(), 2, "{logs}");
}

#[test]
fn test_a_runtime_ends_while_a_mount_query_hangs() {
    let disks = FakeDisks::new(&[("/a", Behaviour::Hang)]);
    let monitor = monitor(&disks, OVERDUE);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async { monitor.poll().wait().await });
    let started = std::time::Instant::now();

    runtime.shutdown_background();

    assert!(started.elapsed() < Duration::from_secs(5));
    disks.set("/a", Behaviour::Fail);
}
