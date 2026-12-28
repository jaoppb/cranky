//! What the bus is told of an action that is run.
use cranky_events::state::notifications::{ActivationToken, Invocation};

use cranky_test_utils::block_on;

use super::*;
use crate::domain::incoming::Residency;
use crate::test_support::Told;

/// A notification offering the action `reply`.
fn offering() -> Incoming {
    note("offer").with_actions(vec!["reply".to_owned(), "Reply".to_owned()])
}

fn invoke(started: &Started, id: u32, key: &str) {
    let invocation = Invocation::new(id, key.to_owned());
    started.ask(NotificationRequest::Invoke(invocation));
}

/// Waits until the requests made so far were handled, which a do not disturb after them shows.
async fn handled(started: &Started) -> NotificationsState {
    started.ask(NotificationRequest::SetDnd(DoNotDisturb::Active));
    let active = |state: &NotificationsState| state.dnd() == DoNotDisturb::Active;
    let state = started.until(active).await;
    started.ask(NotificationRequest::SetDnd(DoNotDisturb::Inactive));
    started
        .until(|state| state.dnd() == DoNotDisturb::Inactive)
        .await;
    state
}

/// What the bus was told, in order: each notice as its number and what it says of it.
fn heard(session: &FakeSessionHandle) -> Vec<(u32, String)> {
    let said = |told| match told {
        Told::Invoked(id, key) => (id, key),
        Told::Closed(close) => (close.id(), format!("closed {}", close.reason().number())),
        Told::Token(id, token) => (id, format!("token {token}")),
    };
    session.told().into_iter().map(said).collect()
}

fn ran(id: u32) -> (u32, String) {
    (id, "reply".to_owned())
}

async fn runs_and_closes() {
    let started = owning(Config::default()).await;
    let id = started.arrive(offering()).await;
    invoke(&started, id, "reply");
    assert_eq!(ids(&handled(&started).await), Vec::<u32>::new());
    assert_eq!(
        heard(&started.session),
        [ran(id), (id, "closed 2".to_owned())]
    );
    started.stop().await;
}

#[test]
fn test_an_action_is_told_before_the_close_it_causes() {
    block_on(runs_and_closes());
}

async fn carries_its_token() {
    let started = owning(Config::default()).await;
    let id = started.arrive(offering()).await;
    let token = ActivationToken::new("t0".to_owned());
    let invocation = Invocation::new(id, "reply".to_owned()).with_token(token);
    started.ask(NotificationRequest::Invoke(invocation));
    handled(&started).await;
    assert_eq!(
        heard(&started.session),
        [
            (id, "token t0".to_owned()),
            ran(id),
            (id, "closed 2".to_owned())
        ]
    );
    started.stop().await;
}

#[test]
fn test_the_token_is_told_before_its_action() {
    block_on(carries_its_token());
}

async fn stays() {
    let started = owning(Config::default()).await;
    let id = started
        .arrive(offering().with_residency(Residency::Resident))
        .await;
    invoke(&started, id, "reply");
    assert_eq!(ids(&handled(&started).await), [id]);
    assert_eq!(heard(&started.session), [ran(id)]);
    started.stop().await;
}

#[test]
fn test_a_resident_entry_is_told_of_and_stays() {
    block_on(stays());
}

async fn unknown() {
    let started = owning(Config::default()).await;
    let id = started.arrive(offering()).await;
    invoke(&started, id, "open");
    invoke(&started, id.saturating_add(1), "reply");
    assert_eq!(ids(&handled(&started).await), [id]);
    assert_eq!(heard(&started.session), []);
    started.stop().await;
}

#[test]
fn test_an_unknown_key_or_number_tells_nothing() {
    block_on(unknown());
}

/// Asks while the name is another's, then takes it back.
async fn asked_without_the_name(started: &Started, id: u32) {
    let other = Owner::new(":1.9".to_owned(), None, None);
    started.session.name(Ownership::HeldBy(other));
    started.until(unavailable).await;
    invoke(started, id, "reply");
    assert_eq!(ids(&handled(started).await), [id]);
    started.session.name(Ownership::Ours);
    started.until(available).await;
}

async fn not_ours() {
    let started = owning(Config::default()).await;
    let id = started.arrive(offering()).await;
    asked_without_the_name(&started, id).await;
    assert_eq!(ids(&handled(&started).await), [id]);
    assert_eq!(heard(&started.session), []);
    started.stop().await;
}

#[test]
fn test_nothing_is_run_while_another_has_the_name() {
    block_on(not_ours());
}

/// Asks while the session is gone.
async fn asked_in_an_outage(started: &Started, id: u32) {
    started.session.end();
    started.until(unavailable).await;
    invoke(started, id, "reply");
    assert_eq!(ids(&handled(started).await), [id]);
}

async fn during_an_outage() {
    let started = owning(Config::default()).await;
    let next = started.bus.accept();
    let id = started.arrive(offering()).await;
    asked_in_an_outage(&started, id).await;
    next.name(Ownership::Ours);
    started.until(available).await;
    assert_eq!(heard(&next), []);
    started.stop().await;
}

#[test]
fn test_nothing_is_run_during_an_outage_or_told_after_it() {
    block_on(during_an_outage());
}
