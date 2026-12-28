//! No line of the log holds what a notification says.
use cranky_events::state::notification_command::{
    ActionOrder, ActionTarget, NotificationCommand, NotificationOrder,
};
use cranky_events::state::notifications::{ActivationToken, Invocation};
use cranky_test_utils::{block_on, capture_logs};

use super::*;

const SECRETS: [&str; 8] = [
    "zq-other",
    "zq-app",
    "zq-summary",
    "zq-body",
    "zq-tag",
    "zq-key",
    "zq-label",
    "zq-token",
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

/// An action that runs, one the entry does not offer, and one the bus fails.
async fn invoked(started: &Started) {
    for (answering, key) in [
        (Answering::Normally, "zq-key"),
        (Answering::Normally, "zq-other"),
        (Answering::Failing, "zq-key"),
    ] {
        started.session.answer(answering);
        let id = started.arrive(secret()).await;
        started.holding(1).await;
        let token = ActivationToken::new("zq-token".to_owned());
        let invocation = Invocation::new(id, key.to_owned()).with_token(token);
        started.ask(NotificationRequest::Invoke(invocation));
        started.ask(NotificationRequest::Clear);
        started.holding(0).await;
    }
}

/// An action the command line runs, and one it is refused.
async fn ordered(started: &Started) {
    started.session.answer(Answering::Normally);
    for key in ["zq-other", "zq-key"] {
        let id = started.arrive(secret()).await;
        let invocation = Invocation::new(id, key.to_owned());
        let order = ActionOrder::new(ActionTarget::Named(invocation));
        let order = order.with_token(ActivationToken::new("zq-token".to_owned()));
        let (answer_tx, answer_rx) = oneshot::channel();
        let command = NotificationCommand::Invoke(order);
        let order = NotificationOrder::new(command, answer_tx);
        started.hub.order_notifications(order);
        answered(answer_rx).await;
        started.ask(NotificationRequest::Clear);
        started.holding(0).await;
    }
}

/// The actions modules run, then those of the command line.
async fn run_actions(started: &Started) {
    invoked(started).await;
    ordered(started).await;
}

/// Every path of a notification with text, through an outage and a stop.
async fn every_path() {
    let started = start(Config::default());
    let next = started.bus.accept();
    started.session.name(Ownership::Ours);
    replaced_repeated_and_closed(&started).await;
    dismissed_twice(&started).await;
    run_actions(&started).await;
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
    assert!(logs.contains("offers no such action"), "{logs}");
    assert!(logs.contains("Ordered to Invoke"), "{logs}");
    assert!(logs.contains("was not sent"), "{logs}");
    for secret in SECRETS {
        assert!(!logs.contains(secret), "{secret} in {logs}");
    }
}
