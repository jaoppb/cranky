//! Do not disturb as the store keeps it.
use cranky_events::state::notification_command::{
    NotificationAnswer, NotificationCommand, NotificationOrder,
};
use cranky_store::domain::{OwnerName, Value};
use cranky_store::ports::{OwnerStore, Store};
use cranky_test_utils::{block_on, capture_logs};

use super::*;

/// A store holding `value` under the service's key.
fn holding(value: Option<Value>) -> Arc<MemoryStore> {
    let saved = Arc::new(MemoryStore::default());
    if let Some(value) = value {
        owner(&saved).set("dnd", value).unwrap();
    }
    saved
}

fn owner(saved: &MemoryStore) -> Arc<dyn OwnerStore> {
    saved.open(&OwnerName::notifications())
}

fn kept(saved: &MemoryStore) -> Option<Value> {
    owner(saved).get("dnd")
}

/// A service that has the name and keeps its data in `saved`.
async fn owning_with(saved: Arc<MemoryStore>) -> Started {
    let hub = Arc::new(SignalHub::new(Config::default()));
    let started = start_keeping(hub, saved);
    started.session.name(Ownership::Ours);
    started.until(available).await;
    started
}

impl Started {
    /// Orders `command` as the command line does and waits for it to be done.
    async fn command(&self, command: NotificationCommand) -> NotificationAnswer {
        let (answer_tx, answer_rx) = oneshot::channel();
        self.hub
            .order_notifications(NotificationOrder::new(command, answer_tx));
        answered(answer_rx).await
    }

    async fn until_dnd(&self, dnd: DoNotDisturb) {
        self.until(|state| state.dnd() == dnd).await;
    }
}

async fn read_at_start(value: Option<Value>, dnd: DoNotDisturb) {
    let started = owning_with(holding(value.clone())).await;
    let state = started.until(available).await;
    assert_eq!(state.dnd(), dnd, "{value:?}");
    assert_eq!(kept(&started.saved), value, "reading writes nothing");
    started.stop().await;
}

#[test]
fn test_the_saved_value_is_published_and_anything_but_true_is_off() {
    let cases = [
        (Some(Value::Bool(true)), DoNotDisturb::Active),
        (Some(Value::Bool(false)), DoNotDisturb::Inactive),
        (Some(Value::Text("yes".to_owned())), DoNotDisturb::Inactive),
        (None, DoNotDisturb::Inactive),
    ];
    for (value, dnd) in cases {
        block_on(read_at_start(value, dnd));
    }
}

async fn requests_are_saved() {
    let started = owning_with(holding(None)).await;
    started.ask(NotificationRequest::SetDnd(DoNotDisturb::Active));
    started.until_dnd(DoNotDisturb::Active).await;
    assert_eq!(kept(&started.saved), Some(Value::Bool(true)));
    started.ask(NotificationRequest::ToggleDnd);
    started.until_dnd(DoNotDisturb::Inactive).await;
    assert_eq!(kept(&started.saved), Some(Value::Bool(false)));
    started.stop().await;
}

#[test]
fn test_a_request_of_a_module_is_saved() {
    block_on(requests_are_saved());
}

async fn orders_are_saved() {
    let started = owning_with(holding(None)).await;
    let steps = [
        (NotificationCommand::SetDnd(DoNotDisturb::Active), true),
        (NotificationCommand::ToggleDnd, false),
        (NotificationCommand::ToggleDnd, true),
    ];
    for (command, active) in steps {
        started.command(command.clone()).await;
        // The save follows the answer in the same turn, so the next answer is after it.
        started.command(NotificationCommand::DndStatus).await;
        assert_eq!(
            kept(&started.saved),
            Some(Value::Bool(active)),
            "{command:?}"
        );
    }
    started.stop().await;
}

#[test]
fn test_an_order_of_the_command_line_is_saved() {
    block_on(orders_are_saved());
}

async fn cleared_goes_off_and_stays_empty() {
    let started = owning_with(holding(Some(Value::Bool(true)))).await;
    owner(&started.saved).clear().unwrap();
    started.until_dnd(DoNotDisturb::Inactive).await;
    started.command(NotificationCommand::DndStatus).await;
    assert_eq!(kept(&started.saved), None);
    started.ask(NotificationRequest::ToggleDnd);
    started.until_dnd(DoNotDisturb::Active).await;
    assert_eq!(kept(&started.saved), Some(Value::Bool(true)));
    started.stop().await;
}

#[test]
fn test_a_clear_turns_it_off_and_leaves_the_owner_empty() {
    block_on(cleared_goes_off_and_stays_empty());
}

async fn toggle_right_after_a_clear() {
    let started = owning_with(holding(Some(Value::Bool(true)))).await;
    owner(&started.saved).clear().unwrap();
    // Asked before the service could see the clear.
    let answer = started.command(NotificationCommand::ToggleDnd).await;
    assert_eq!(answer, NotificationAnswer::Dnd(DoNotDisturb::Active));
    started.command(NotificationCommand::DndStatus).await;
    assert_eq!(kept(&started.saved), Some(Value::Bool(true)));
    started.stop().await;
}

#[test]
fn test_an_order_made_after_a_clear_acts_on_the_cleared_value() {
    block_on(toggle_right_after_a_clear());
}

/// Leaves no room in the service's owner for another key.
fn fill(saved: &MemoryStore) {
    let owner = owner(saved);
    let mut length = 64 * 1024;
    while owner
        .set("filler", Value::Text("x".repeat(length)))
        .is_err()
    {
        length = length.saturating_sub(1);
    }
}

async fn full_owner() {
    let saved = holding(None);
    fill(&saved);
    let started = owning_with(saved).await;
    started.ask(NotificationRequest::ToggleDnd);
    started.until_dnd(DoNotDisturb::Active).await;
    assert_eq!(kept(&started.saved), None);
    started.stop().await;
}

#[test]
fn test_a_value_that_cannot_be_saved_still_holds_for_the_run_and_is_logged() {
    let logs = capture_logs(|| block_on(full_owner()));
    assert!(logs.contains("Do not disturb is not remembered"), "{logs}");
}
