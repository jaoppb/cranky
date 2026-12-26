//! How often the hub's state changes.
use std::sync::atomic::{AtomicU32, Ordering};

use cranky_test_utils::block_on;
use tokio::time::Instant;

use super::*;

/// Counts the changes of the state of `hub` from now on.
fn count_changes(hub: &SignalHub) -> Arc<AtomicU32> {
    let mut states = hub.notifications_rx();
    states.mark_unchanged();
    let count = Arc::new(AtomicU32::new(0));
    let counted = Arc::clone(&count);
    tokio::spawn(async move {
        while states.changed().await.is_ok() {
            counted.fetch_add(1, Ordering::SeqCst);
        }
    });
    count
}

/// Sends the notifications `0` to `999` and waits until every one is answered and the newest is
/// published.
async fn a_thousand_arrive(started: &Started) -> NotificationsState {
    let answers: Vec<_> = (0..1000)
        .map(|number| started.session.arrive(note(&number.to_string())))
        .collect();
    for answer in answers {
        answered(answer).await;
    }
    let newest = |item: &NotificationItem| item.summary() == "999";
    started
        .until(|state| state.items().first().is_some_and(newest))
        .await
}

#[test]
fn test_a_thousand_arrivals_publish_at_most_once_per_window_and_end_with_the_newest() {
    block_on(async {
        let started = owning(Config::default()).await;
        let changes = count_changes(&started.hub);
        let since = Instant::now();
        let state = a_thousand_arrive(&started).await;
        let windows = since.elapsed().as_millis() / WINDOW.as_millis();
        tokio::task::yield_now().await;
        let changes = u128::from(changes.load(Ordering::SeqCst));
        assert!(changes <= windows + 2, "{changes} in {windows} windows");
        assert_eq!(state.items().len(), 50);
        assert_eq!(state.items()[49].summary(), "950");
        started.stop().await;
    });
}

#[test]
fn test_an_arrival_alone_is_published_without_waiting() {
    block_on(async {
        let started = owning(Config::default()).await;
        tokio::time::sleep(WINDOW * 2).await;
        let since = Instant::now();
        started.arrive(note("a")).await;
        started.holding(1).await;
        assert!(since.elapsed() < WINDOW / 2, "{:?}", since.elapsed());
        started.stop().await;
    });
}

#[test]
fn test_an_event_that_changes_nothing_wakes_no_subscriber() {
    block_on(async {
        let started = owning(Config::default()).await;
        tokio::time::sleep(WINDOW * 2).await;
        let changes = count_changes(&started.hub);
        started.ask(NotificationRequest::MarkRead);
        tokio::time::sleep(WINDOW * 2).await;
        assert_eq!(changes.load(Ordering::SeqCst), 0);
        started.stop().await;
    });
}

#[test]
fn test_nothing_wakes_the_loop_without_a_deadline() {
    block_on(async {
        let started = owning(Config::default()).await;
        tokio::time::sleep(WINDOW * 2).await;
        let waits = started.session.waits();
        tokio::time::sleep(WINDOW * 2).await;
        assert_eq!(started.session.waits(), waits);
        started.stop().await;
    });
}
