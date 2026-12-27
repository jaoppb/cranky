//! What a change of a monitor's size does to a running module.
use super::run_harness::{Running, SUBS, clickable, settle, start};
use crate::test_support::RecordingModulePort;
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::{Scale, Size};
use std::collections::HashMap;

/// A run loop on DP-1 and DP-2 that has handled both, with its log emptied.
async fn on_two_monitors() -> Running {
    let running = start(RecordingModulePort::new(clickable(), SUBS.to_vec())).await;
    let scales = ["DP-1", "DP-2"].map(|name| (MonitorId::new(name), Scale::new(1.0)));
    running
        .wiring
        .hub
        .monitor_scales_tx()
        .send_replace(HashMap::from(scales));
    running
}

/// Tells the hub the size of DP-1 and of DP-2.
fn resize(running: &Running, [first, second]: [Size; 2]) {
    let sizes = [("DP-1", first), ("DP-2", second)];
    let sizes = sizes.map(|(name, size)| (MonitorId::new(name), size));
    running
        .wiring
        .hub
        .monitor_sizes_tx()
        .send_replace(HashMap::from(sizes));
}

#[test]
fn a_new_size_renders_that_monitor_alone_without_a_refresh() {
    cranky_test_utils::block_on(async {
        let running = on_two_monitors().await;
        let wide = Size::new(1920, 1080);
        resize(&running, [wide, wide]);
        settle().await;
        running.take();

        resize(&running, [wide, Size::new(1080, 1920)]);
        settle().await;
        let log = running.take();

        let rendered: Vec<&str> = log.rendered().iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(rendered, ["DP-2"]);
        assert_eq!((log.syncs(), log.refreshes().len()), (1, 0));
        running.task.abort();
    });
}

#[test]
fn the_same_sizes_again_wake_nothing() {
    cranky_test_utils::block_on(async {
        let running = on_two_monitors().await;
        let wide = Size::new(1920, 1080);
        resize(&running, [wide, wide]);
        settle().await;
        running.take();

        resize(&running, [wide, wide]);
        settle().await;
        let log = running.take();

        assert_eq!((log.renders(), log.syncs()), (0, 0));
        running.task.abort();
    });
}
