//! The session bus going away and coming back.
use cranky_test_utils::{block_on, capture_logs};
use tokio::time::Instant;

use super::*;

const fn millis(count: u64) -> Duration {
    Duration::from_millis(count)
}

#[test]
fn test_a_lost_bus_keeps_the_list_and_the_next_session_has_the_same_items_and_ids() {
    block_on(async {
        let started = start(Config::default());
        let next = started.bus.accept();
        started.session.name(Ownership::Ours);
        let first = started.arrive(note("a")).await;
        started
            .until(|state| available(state) && state.items().len() == 1)
            .await;
        let lost = Instant::now();
        started.session.end();
        let state = started.until(unavailable).await;
        assert_eq!(ids(&state), [first]);
        next.name(Ownership::Ours);
        let state = started.until(available).await;
        assert_eq!(ids(&state), [first]);
        assert!(started.bus.connects()[1].duration_since(lost) >= millis(20));
        let second = answered(next.arrive(note("b"))).await;
        assert_eq!(second, first + 1);
        started.stop().await;
    });
}

/// Starts a service whose first three connections fail, and checks the waits between them.
async fn waits_grow_over_three_failures() {
    let hub = Arc::new(SignalHub::new(Config::default()));
    let bus = FakeBus::default();
    bus.refuse();
    bus.refuse();
    bus.refuse();
    let session = bus.accept();
    session.name(Ownership::Ours);
    let service = NotificationService::new(Box::new(bus.clone()), &hub, &MemoryStore::default());
    let (stop, stopping) = oneshot::channel();
    let task = tokio::spawn(service.run(async move {
        let _ = stopping.await;
    }));
    state_of(&hub, available).await;
    let tried = bus.connects();
    let gaps: Vec<_> = tried
        .windows(2)
        .map(|pair| pair[1].duration_since(pair[0]))
        .collect();
    assert_eq!(gaps.len(), 3);
    assert!(gaps[0] >= millis(20), "{gaps:?}");
    assert!(gaps[1] >= millis(40), "{gaps:?}");
    assert!(gaps[2] >= millis(80), "{gaps:?}");
    stopped(stop, task).await;
}

#[test]
fn test_failed_connections_wait_longer_each_time_and_warn_once() {
    let logs = capture_logs(|| block_on(waits_grow_over_three_failures()));
    assert_eq!(logs.matches("retrying").count(), 1, "{logs}");
}

#[test]
fn test_a_session_that_lasted_starts_the_waits_again() {
    block_on(async {
        let started = start(Config::default());
        let second = started.bus.accept();
        let third = started.bus.accept();
        let fourth = started.bus.accept();
        started.session.end();
        second.end();
        third.name(Ownership::Ours);
        started.until(available).await;
        tokio::time::sleep(millis(250)).await;
        let lost = Instant::now();
        third.end();
        fourth.name(Ownership::Ours);
        started.until(unavailable).await;
        started.until(available).await;
        let waited = started.bus.connects()[3].duration_since(lost);
        assert!(waited < millis(70), "{waited:?}");
        started.stop().await;
    });
}

#[test]
fn test_requests_during_an_outage_are_applied_and_their_closes_never_told() {
    block_on(async {
        let started = start(Config::default());
        for _ in 0..3 {
            started.bus.refuse();
        }
        let next = started.bus.accept();
        started.session.name(Ownership::Ours);
        let id = started.arrive(note("a")).await;
        started
            .until(|state| available(state) && state.items().len() == 1)
            .await;
        started.session.end();
        started.until(unavailable).await;
        started.ask(NotificationRequest::Dismiss(id));
        started.holding(0).await;
        next.name(Ownership::Ours);
        started.until(available).await;
        assert_eq!(told(&next), []);
        started.stop().await;
    });
}
