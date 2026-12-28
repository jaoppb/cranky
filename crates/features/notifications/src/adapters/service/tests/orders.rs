//! The orders of the command line, answered after they are done.
use cranky_events::state::notification_command::{
    Absence, ActionOrder, ActionTarget, NotificationAnswer, NotificationCommand, NotificationOrder,
};
use cranky_events::state::notifications::{ActivationToken, Invocation};
use cranky_test_utils::{block_on, capture_logs};

use super::*;
use crate::domain::incoming::Residency;
use crate::test_support::Told;

impl Started {
    /// Orders `command` and waits for the answer.
    async fn order(&self, command: NotificationCommand) -> NotificationAnswer {
        let (answer_tx, answer_rx) = oneshot::channel();
        self.hub
            .order_notifications(NotificationOrder::new(command, answer_tx));
        within(answer_rx).await
    }
}

async fn within(answer: oneshot::Receiver<NotificationAnswer>) -> NotificationAnswer {
    tokio::time::timeout(PATIENCE, answer)
        .await
        .expect("no answer")
        .expect("the order was dropped")
}

/// The ids and the unread number of the list the service answers with.
async fn listed(started: &Started) -> Vec<u32> {
    match started.order(NotificationCommand::List).await {
        NotificationAnswer::List(state) => ids(&state),
        other => panic!("no list: {other:?}"),
    }
}

#[test]
fn test_the_list_is_the_store_of_now_not_the_published_one() {
    block_on(async {
        let started = owning(Config::default()).await;
        let first = started.arrive(note("a")).await;
        let second = started.arrive(note("b")).await;
        // The second publishing is held back by the window; the answer is not.
        assert_eq!(listed(&started).await, [second, first]);
        started.stop().await;
    });
}

#[test]
fn test_dismiss_with_no_id_takes_the_newest_toast_and_then_the_newest_entry() {
    block_on(async {
        let started = owning(config("timeout_ms = 1000")).await;
        let shown = started
            .arrive(note("a").with_urgency(Urgency::Critical))
            .await;
        let expired = started.arrive(note("b")).await;
        started
            .until(|state| toast_of(state, expired) == Some(Toast::Hidden))
            .await;
        let done = started.order(NotificationCommand::Dismiss(None)).await;
        assert_eq!(done, NotificationAnswer::Done);
        assert_eq!(listed(&started).await, [expired], "{shown} was the toast");
        started.order(NotificationCommand::Dismiss(None)).await;
        assert_eq!(listed(&started).await, Vec::<u32>::new());
        assert_eq!(told(&started.session).len(), 2);
        started.stop().await;
    });
}

#[test]
fn test_an_empty_list_is_done_and_an_unknown_id_is_not() {
    block_on(async {
        let started = owning(Config::default()).await;
        for command in [
            NotificationCommand::Dismiss(None),
            NotificationCommand::Clear,
        ] {
            assert_eq!(started.order(command).await, NotificationAnswer::Done);
        }
        let unknown = started.order(NotificationCommand::Dismiss(Some(9))).await;
        assert_eq!(unknown, NotificationAnswer::Unknown(9));
        started.stop().await;
    });
}

#[test]
fn test_do_not_disturb_is_answered_with_what_it_now_is() {
    block_on(async {
        let started = owning(Config::default()).await;
        let answers = [
            (NotificationCommand::DndStatus, DoNotDisturb::Inactive),
            (NotificationCommand::ToggleDnd, DoNotDisturb::Active),
            (NotificationCommand::ToggleDnd, DoNotDisturb::Inactive),
            (
                NotificationCommand::SetDnd(DoNotDisturb::Active),
                DoNotDisturb::Active,
            ),
            (NotificationCommand::DndStatus, DoNotDisturb::Active),
        ];
        for (command, dnd) in answers {
            let answer = started.order(command.clone()).await;
            assert_eq!(answer, NotificationAnswer::Dnd(dnd), "{command:?}");
        }
        started
            .until(|state| state.dnd() == DoNotDisturb::Active)
            .await;
        started.stop().await;
    });
}

#[test]
fn test_without_the_name_every_order_says_why_and_does_nothing() {
    block_on(async {
        let started = start(Config::default());
        // The service borrows the orders once it runs.
        tokio::task::yield_now().await;
        let unnamed = started.order(NotificationCommand::List).await;
        assert_eq!(unnamed, NotificationAnswer::Unavailable(Absence::NoName));
        started.session.name(Ownership::Ours);
        started.until(available).await;
        started
            .session
            .name(Ownership::HeldBy(Owner::new(":1.9".to_owned(), None, None)));
        started.until(unavailable).await;
        let held = started.order(NotificationCommand::ToggleDnd).await;
        let owner = Absence::HeldBy(":1.9".to_owned());
        assert_eq!(held, NotificationAnswer::Unavailable(owner.clone()));
        let run = started.order(run(ActionTarget::Newest)).await;
        assert_eq!(run, NotificationAnswer::Unavailable(owner));
        started.session.name(Ownership::Ours);
        started.until(available).await;
        let status = started.order(NotificationCommand::DndStatus).await;
        assert_eq!(status, NotificationAnswer::Dnd(DoNotDisturb::Inactive));
        started.stop().await;
    });
}

#[test]
fn test_an_order_nobody_waits_for_is_left_undone() {
    block_on(async {
        let started = owning(Config::default()).await;
        let (answer_tx, answer_rx) = oneshot::channel();
        drop(answer_rx);
        let order = NotificationOrder::new(NotificationCommand::ToggleDnd, answer_tx);
        started.hub.order_notifications(order);
        let status = started.order(NotificationCommand::DndStatus).await;
        assert_eq!(status, NotificationAnswer::Dnd(DoNotDisturb::Inactive));
        started.stop().await;
    });
}

fn run(target: ActionTarget) -> NotificationCommand {
    NotificationCommand::Invoke(ActionOrder::new(target))
}

fn named(id: u32, key: &str) -> NotificationCommand {
    run(ActionTarget::Named(Invocation::new(id, key.to_owned())))
}

/// A notification saying `summary` and offering the actions of `keys`; two that say the same
/// would be one repeated entry.
fn offering(summary: &str, keys: &[&str]) -> Incoming {
    let actions = keys.iter().flat_map(|key| [*key, *key]);
    note(summary).with_actions(actions.map(str::to_owned).collect())
}

/// Fails unless `command` is answered with `answer`.
async fn answers(started: &Started, command: NotificationCommand, answer: NotificationAnswer) {
    assert_eq!(started.order(command).await, answer);
}

/// Fails unless the list holds `ids` and the bus was told of the actions of `ran`.
async fn holds_and_ran(started: &Started, ids: &[u32], ran: &[(u32, &str)]) {
    assert_eq!(listed(started).await, ids);
    let ran = ran.iter().map(|&(id, key)| (id, key.to_owned()));
    assert_eq!(invoked(&started.session), ran.collect::<Vec<_>>());
}

/// The keys the bus was told of, with their numbers.
fn invoked(session: &FakeSessionHandle) -> Vec<(u32, String)> {
    let ran = |told| match told {
        Told::Invoked(id, key) => Some((id, key)),
        Told::Closed(_) | Told::Token(..) => None,
    };
    session.told().into_iter().filter_map(ran).collect()
}

async fn newest_is_run() {
    let started = owning(Config::default()).await;
    let older = started.arrive(offering("older", &["default"])).await;
    let newer = started.arrive(offering("newer", &["default"])).await;
    let newest = run(ActionTarget::Newest);
    answers(&started, newest, NotificationAnswer::Done).await;
    holds_and_ran(&started, &[older], &[(newer, "default")]).await;
    started.stop().await;
}

#[test]
fn test_an_action_with_no_number_runs_the_default_of_the_newest_entry() {
    block_on(newest_is_run());
}

async fn no_looking_back() {
    let started = owning(Config::default()).await;
    let older = started.arrive(offering("older", &["default"])).await;
    let newer = started.arrive(offering("newer", &["reply"])).await;
    let newest = run(ActionTarget::Newest);
    let refused = NotificationAnswer::NoDefaultAction(newer);
    answers(&started, newest, refused).await;
    holds_and_ran(&started, &[newer, older], &[]).await;
    started.stop().await;
}

#[test]
fn test_an_older_default_action_is_never_reached_with_no_number() {
    block_on(no_looking_back());
}

/// Each thing that is not there, with its refusal; `id` offers `reply` alone.
fn refused_orders(id: u32) -> [(NotificationCommand, NotificationAnswer); 5] {
    let no_default = NotificationAnswer::NoDefaultAction(id);
    [
        (named(id, "open"), NotificationAnswer::NoAction(id)),
        (named(id, "default"), NotificationAnswer::NoAction(id)),
        (run(ActionTarget::Default(id)), no_default),
        (named(9, "reply"), NotificationAnswer::Unknown(9)),
        (
            run(ActionTarget::Default(9)),
            NotificationAnswer::Unknown(9),
        ),
    ]
}

async fn refusals() {
    let started = owning(Config::default()).await;
    let id = started.arrive(offering("one", &["reply"])).await;
    for (command, answer) in refused_orders(id) {
        answers(&started, command, answer).await;
    }
    holds_and_ran(&started, &[id], &[]).await;
    started.stop().await;
}

#[test]
fn test_what_the_entry_does_not_offer_is_refused_and_runs_nothing() {
    block_on(refusals());
}

/// Runs `reply` of the entry `id` with a token.
fn reply_with_token(id: u32) -> NotificationCommand {
    let invocation = Invocation::new(id, "reply".to_owned());
    let order = ActionOrder::new(ActionTarget::Named(invocation));
    let order = order.with_token(ActivationToken::new("t0".to_owned()));
    NotificationCommand::Invoke(order)
}

/// Fails unless the bus was told the token `t0` and then an action.
fn token_came_first(session: &FakeSessionHandle) {
    let told = session.told();
    let in_order = matches!(&told[..], [Told::Token(_, token), Told::Invoked(..)] if token == "t0");
    assert!(in_order, "{told:?}");
}

async fn resident_with_a_token() {
    let started = owning(Config::default()).await;
    let resident = offering("one", &["reply"]).with_residency(Residency::Resident);
    let id = started.arrive(resident).await;
    let command = reply_with_token(id);
    answers(&started, command, NotificationAnswer::Done).await;
    holds_and_ran(&started, &[id], &[(id, "reply")]).await;
    token_came_first(&started.session);
    started.stop().await;
}

#[test]
fn test_a_resident_entry_stays_and_the_token_goes_first() {
    block_on(resident_with_a_token());
}

async fn nothing_to_run() {
    let started = owning(Config::default()).await;
    let done = started.order(run(ActionTarget::Newest)).await;
    assert_eq!(done, NotificationAnswer::Done);
    assert_eq!(invoked(&started.session), []);
    started.stop().await;
}

#[test]
fn test_an_action_with_an_empty_list_is_done() {
    block_on(nothing_to_run());
}

#[test]
fn test_listing_puts_no_text_in_the_log() {
    let logs = capture_logs(|| {
        block_on(async {
            let started = owning(Config::default()).await;
            started.arrive(note("zebrasummary")).await;
            listed(&started).await;
            started.order(NotificationCommand::Dismiss(None)).await;
            started.stop().await;
        });
    });
    assert!(logs.contains("Ordered to List"), "{logs}");
    assert!(!logs.contains("zebrasummary"), "{logs}");
}
