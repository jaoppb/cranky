//! No line of the log holds what a notification says.
use cranky_test_utils::{block_on, capture_logs};

use super::*;

const SECRETS: [&str; 6] = [
    "zq-app",
    "zq-summary",
    "zq-body",
    "zq-tag",
    "zq-key",
    "zq-label",
];

fn secret() -> Incoming {
    let actions = vec!["zq-key".to_owned(), "zq-label".to_owned()];
    Incoming::new(("zq-app", "zq-summary", "zq-body"))
        .with_tag("zq-tag".to_owned())
        .with_actions(actions)
}

/// An arrival, a replacement, a repeat and a close.
async fn replaced_repeated_and_closed(started: &Started) {
    let id = started.arrive(secret()).await;
    started.arrive(secret().with_replaces_id(id)).await;
    started.arrive(secret()).await;
    answered(started.session.ask_close(id)).await;
}

/// A dismiss whose close the bus takes, and one whose close it fails.
async fn dismissed_twice(started: &Started) {
    for answering in [Answering::Normally, Answering::Failing] {
        started.session.answer(answering);
        let id = started.arrive(secret()).await;
        started.holding(1).await;
        started.ask(NotificationRequest::Dismiss(id));
        started.holding(0).await;
    }
}

/// Every path of a notification with text, through an outage and a stop.
async fn every_path() {
    let started = start(Config::default());
    let next = started.bus.accept();
    started.session.name(Ownership::Ours);
    replaced_repeated_and_closed(&started).await;
    dismissed_twice(&started).await;
    started.arrive(secret()).await;
    started.session.end();
    started.until(unavailable).await;
    next.name(Ownership::Ours);
    started.until(available).await;
    started.stop().await;
}

#[test]
fn test_no_log_line_holds_notification_text() {
    let logs = capture_logs(|| block_on(every_path()));
    assert!(logs.contains("Notification 1 arrived"), "{logs}");
    assert!(logs.contains("retrying"), "{logs}");
    for secret in SECRETS {
        assert!(!logs.contains(secret), "{secret} in {logs}");
    }
}
