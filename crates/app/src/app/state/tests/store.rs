//! `store.clear` on a running app: what is dropped, which modules reload and what is answered.

use super::fakes::RecordingDisplay;
use super::fixtures::{drain, harness};
use super::reload::bar_and_clock;
use cranky_config::domain::Config;
use cranky_control::domain::{ClearReport, ClearTarget, ControlCommand, ControlRequest, Reply};
use cranky_control::instances::Answer;
use cranky_store::adapters::MemoryStore;
use cranky_store::domain::{OwnerName, Value};
use cranky_store::ports::Store;
use std::sync::Arc;
use tokio::sync::oneshot;

/// Whether the client still waits for the answer.
#[derive(Clone, Copy)]
enum Client {
    Waiting,
    GaveUp,
}

struct Outcome {
    reply: Option<Reply>,
    reloads: Vec<String>,
    display: Vec<String>,
}

fn saved_by(owners: &[&str]) -> Arc<MemoryStore> {
    let store = Arc::new(MemoryStore::default());
    for owner in owners {
        let owner = OwnerName::parse(owner).unwrap();
        store.open(&owner).set("runs", Value::Bool(true)).unwrap();
    }
    store
}

fn kept(store: &MemoryStore) -> Vec<String> {
    let owners = store.owners().unwrap();
    owners
        .iter()
        .map(|owner| owner.as_str().to_string())
        .collect()
}

fn clear(store: &Arc<MemoryStore>, target: ClearTarget, client: Client) -> Outcome {
    cranky_test_utils::block_on(async {
        let registry = bar_and_clock();
        let calls = registry.calls.clone();
        let mut app = harness(Config::default(), registry).app;
        app.set_store(Arc::<MemoryStore>::clone(store));
        drain(&calls);
        let mut display = RecordingDisplay::new();
        let (reply_tx, reply_rx) = oneshot::channel();
        let mut reply_rx = match client {
            Client::Waiting => Some(reply_rx),
            Client::GaveUp => {
                drop(reply_rx);
                None
            }
        };

        let command = ControlCommand::StoreClear(target);
        app.handle_control_request(ControlRequest::new(command, reply_tx), &mut display);

        let mut reloads = drain(&calls);
        reloads.sort();
        Outcome {
            reply: reply_rx.as_mut().map(|waiting| waiting.try_recv().unwrap()),
            reloads,
            display: drain(&display.calls()),
        }
    })
}

fn named(names: &[&str]) -> ClearTarget {
    ClearTarget::Named(names.iter().map(|name| (*name).to_string()).collect())
}

fn cleared(names: &[&str]) -> Answer {
    let names = names.iter().map(|name| (*name).to_string()).collect();
    Answer::Cleared(ClearReport::new(names, Vec::new()))
}

#[test]
fn test_clearing_a_named_owner_empties_it_alone_and_reloads_its_module() {
    let store = saved_by(&["clock", "bar"]);

    let outcome = clear(&store, named(&["clock", "clock"]), Client::Waiting);

    assert_eq!(outcome.reply, Some(Ok(cleared(&["clock"]))));
    assert_eq!(outcome.reloads, ["reload clock"]);
    assert_eq!(outcome.display, ["render"]);
    assert_eq!(kept(&store), ["bar"]);
}

#[test]
fn test_a_named_owner_with_nothing_saved_reloads_its_module_and_is_not_listed() {
    let store = saved_by(&[]);

    let outcome = clear(&store, named(&["clock", "weather"]), Client::Waiting);

    assert_eq!(outcome.reply, Some(Ok(cleared(&[]))));
    assert_eq!(outcome.reloads, ["reload clock"]);
}

#[test]
fn test_clearing_all_reloads_only_the_modules_that_had_something_saved() {
    let store = saved_by(&["clock", "cranky.notifications"]);

    let outcome = clear(&store, ClearTarget::All, Client::Waiting);

    assert_eq!(
        outcome.reply,
        Some(Ok(cleared(&["clock", "cranky.notifications"])))
    );
    assert_eq!(outcome.reloads, ["reload clock"]);
    assert_eq!(kept(&store), Vec::<String>::new());
}

#[test]
fn test_a_name_that_is_no_owner_is_refused_before_anything_is_deleted() {
    let store = saved_by(&["clock"]);

    let outcome = clear(&store, named(&["clock", "../clock"]), Client::Waiting);

    assert_eq!(outcome.reply.unwrap().unwrap_err().code(), "bad_request");
    assert_eq!(outcome.reloads, Vec::<String>::new());
    assert_eq!(kept(&store), ["clock"]);
}

#[test]
fn test_nothing_is_deleted_for_a_client_that_was_told_the_bar_is_busy() {
    let store = saved_by(&["clock"]);

    let outcome = clear(&store, ClearTarget::All, Client::GaveUp);

    assert_eq!(outcome.reloads, Vec::<String>::new());
    assert_eq!(kept(&store), ["clock"]);
}
