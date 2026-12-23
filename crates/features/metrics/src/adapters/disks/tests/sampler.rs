//! The sampler and the disk monitor together.
use super::{Behaviour, FakeDisks, OVERDUE, monitor, settle};
use crate::adapters::{DiskMonitor, SysinfoAdapter};
use cranky_config::domain::Config;
use cranky_config::domain::MetricsConfig;
use cranky_events::signals::SignalHub;
use cranky_events::state::metrics::MetricsState;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

/// Longer than any test waits, so only the first and the early pass are published.
const LONG_INTERVAL: u64 = 60_000;

/// A sampler over `disks` with queries overdue after `OVERDUE`, and the channel it publishes on.
fn sampler(
    disks: &DiskMonitor,
    disk: &str,
    interval: u64,
) -> (tokio::task::JoinHandle<()>, watch::Receiver<MetricsState>) {
    let config: MetricsConfig = serde_json::from_value(serde_json::json!({
        "disk": disk,
        "update_interval_ms": interval,
    }))
    .unwrap();
    let hub = Arc::new(SignalHub::new(Config::default()));
    let rx = hub.metrics_rx();
    let task = SysinfoAdapter::new(config, hub, disks.clone()).start();
    (task, rx)
}

/// The mount points of the next sample on `rx`.
async fn next_disks(rx: &mut watch::Receiver<MetricsState>) -> Vec<String> {
    let wait = Duration::from_secs(5);
    tokio::time::timeout(wait, rx.changed())
        .await
        .expect("a sample in time")
        .expect("the sampler runs");
    rx.borrow_and_update()
        .disks()
        .iter()
        .map(|disk| disk.mount_point().as_str().to_owned())
        .collect()
}

#[test]
fn test_with_disk_off_no_mount_is_listed_or_queried() {
    cranky_test_utils::block_on(async {
        let fake = FakeDisks::new(&[("/a", Behaviour::Answer(1))]);
        let disks = monitor(&fake, OVERDUE);
        let (_task, mut rx) = sampler(&disks, "disabled", 10);

        for _ in 0..3 {
            assert_eq!(next_disks(&mut rx).await, Vec::<String>::new());
        }

        assert_eq!((fake.listings(), fake.queries("/a")), (0, 0));
    });
}

/// The first sample goes out without waiting for a query, and the early pass brings the disks
/// long before the interval ends.
#[test]
fn test_the_early_pass_publishes_the_healthy_disks_before_the_interval() {
    cranky_test_utils::block_on(async {
        let fake = FakeDisks::new(&[("/a", Behaviour::Answer(1)), ("/hung", Behaviour::Hang)]);
        let disks = monitor(&fake, OVERDUE);
        let (_task, mut rx) = sampler(&disks, "absolute", LONG_INTERVAL);

        assert_eq!(next_disks(&mut rx).await, Vec::<String>::new());
        assert_eq!(next_disks(&mut rx).await, ["/a"]);
        fake.set("/hung", Behaviour::Fail);
    });
}

#[test]
fn test_regular_samples_go_on_while_a_mount_hangs() {
    cranky_test_utils::block_on(async {
        let fake = FakeDisks::new(&[("/a", Behaviour::Answer(1)), ("/hung", Behaviour::Hang)]);
        let disks = monitor(&fake, OVERDUE);
        let (_task, mut rx) = sampler(&disks, "absolute", 10);

        while next_disks(&mut rx).await.is_empty() {}
        for _ in 0..5 {
            assert_eq!(next_disks(&mut rx).await, ["/a"]);
        }

        assert_eq!(fake.queries("/hung"), 1);
        fake.set("/hung", Behaviour::Fail);
    });
}

#[test]
fn test_a_restarted_sampler_publishes_nothing_read_before_the_stop() {
    cranky_test_utils::block_on(async {
        let fake = FakeDisks::new(&[("/hung", Behaviour::Hang)]);
        let disks = monitor(&fake, OVERDUE);
        let (task, mut rx) = sampler(&disks, "absolute", LONG_INTERVAL);
        next_disks(&mut rx).await;
        next_disks(&mut rx).await;
        task.abort();

        fake.set("/hung", Behaviour::Answer(9));
        settle(&disks, 0).await;
        fake.set("/hung", Behaviour::Hang);
        let (_task, mut rx) = sampler(&disks, "absolute", LONG_INTERVAL);

        assert_eq!(next_disks(&mut rx).await, Vec::<String>::new());
        assert_eq!(next_disks(&mut rx).await, Vec::<String>::new());
        assert_eq!(fake.queries("/hung"), 2);
        fake.set("/hung", Behaviour::Fail);
    });
}
