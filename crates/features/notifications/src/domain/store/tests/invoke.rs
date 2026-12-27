//! What running an action does to the entry.
use super::*;
use crate::domain::incoming::Residency;
use cranky_events::state::notifications::Invocation;

/// A notification offering the actions of `keys`.
fn offering(keys: &[&str]) -> Incoming {
    let flat = keys.iter().flat_map(|key| [*key, "Label"]);
    note("offer").with_actions(flat.map(str::to_owned).collect())
}

fn resident(keys: &[&str]) -> Incoming {
    offering(keys).with_residency(Residency::Resident)
}

#[test]
fn test_an_action_of_a_passing_entry_dismisses_it() {
    let mut bench = Bench::new();
    let id = bench.send(offering(&["default", "reply"]));
    let ran = bench.store.invoke(id, "reply");
    assert_eq!(ran, Invoked::Ran(Some(dismissed(id))));
    assert_eq!(bench.ids(), Vec::<u32>::new());
}

#[test]
fn test_an_action_of_a_resident_entry_leaves_it_as_it_was() {
    let mut bench = Bench::new();
    let id = bench.send(resident(&["reply"]));
    let before = (bench.state(), bench.deadline());
    assert_eq!(bench.toast(id), Toast::Shown);
    assert_eq!(bench.state().unread(), 1);
    for _ in 0..2 {
        assert_eq!(bench.store.invoke(id, "reply"), Invoked::Ran(None));
        assert_eq!((bench.state(), bench.deadline()), before);
    }
}

#[test]
fn test_what_the_entry_does_not_offer_is_unknown_and_changes_nothing() {
    let mut bench = Bench::new();
    let id = bench.send(offering(&["reply"]));
    let before = bench.state();
    for (asked, key) in [
        (id.saturating_add(1), "reply"),
        (id, "open"),
        (id, "default"),
    ] {
        assert_eq!(bench.store.invoke(asked, key), Invoked::Unknown);
    }
    assert_eq!(bench.state(), before);
}

#[test]
fn test_a_replacement_brings_its_own_actions_and_residency() {
    let mut bench = Bench::new();
    let id = bench.send(resident(&["old"]));
    bench.send(offering(&["new"]).with_replaces_id(id));
    assert_eq!(bench.store.invoke(id, "old"), Invoked::Unknown);
    let ran = bench.store.invoke(id, "new");
    assert_eq!(ran, Invoked::Ran(Some(dismissed(id))));
}

#[test]
fn test_a_request_to_invoke_returns_the_close_it_caused() {
    let mut bench = Bench::new();
    let id = bench.send(offering(&["reply"]));
    let request = |key: &str| NotificationRequest::Invoke(Invocation::new(id, key.into()));
    assert_eq!(bench.store.apply(request("open")), []);
    assert_eq!(bench.store.apply(request("reply")), [dismissed(id)]);
}

#[test]
fn test_no_debug_output_prints_an_action_key() {
    let mut bench = Bench::new();
    let incoming = resident(&["zq-key"]);
    let request = NotificationRequest::Invoke(Invocation::new(1, "zq-key".into()));
    bench.send(incoming.clone());
    let printed = format!("{incoming:?} {request:?} {:?}", bench.store);
    assert!(!printed.contains("zq-key"), "{printed}");
}
