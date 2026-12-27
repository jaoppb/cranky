//! What each hint does to the entry the store makes of a notification.
use std::collections::HashMap;
use std::time::Instant;

use cranky_events::state::notifications::{NotificationItem, Urgency};
use zbus::{OwnedVariant, Variant};

use super::applied;
use crate::domain::incoming::Incoming;
use crate::domain::moment::Moment;
use crate::domain::store::{Invoked, Store};

type Hints = Vec<(&'static str, Variant<'static>)>;

fn map(hints: Hints) -> HashMap<String, OwnedVariant> {
    hints
        .into_iter()
        .map(|(name, value)| (name.to_owned(), OwnedVariant::try_from(value).unwrap()))
        .collect()
}

fn hinted(hints: Hints) -> Incoming {
    applied(Incoming::new(("mail", "new", "body")), &map(hints))
}

/// The entry of the only notification `hints` qualifies.
fn item(hints: Hints) -> NotificationItem {
    let mut store = Store::new(std::time::Duration::from_secs(5));
    store.notify(hinted(hints), Moment::new(0, Instant::now()));
    store
        .state(cranky_events::state::notifications::Service::Available)
        .items()[0]
        .clone()
}

/// How many entries are left of two notifications, one after the other.
fn entries(first: Hints, second: Hints) -> usize {
    let mut store = Store::new(std::time::Duration::from_secs(5));
    let now = Moment::new(0, Instant::now());
    store.notify(hinted(first), now);
    let other = applied(Incoming::new(("mail", "other", "text")), &map(second));
    store.notify(other, now);
    store
        .state(cranky_events::state::notifications::Service::Available)
        .items()
        .len()
}

#[test]
fn test_urgency_is_read_from_any_integer_type() {
    let urgency = |value| item(vec![("urgency", value)]).urgency();
    assert_eq!(urgency(Variant::U8(0)), Urgency::Low);
    assert_eq!(urgency(Variant::I32(1)), Urgency::Normal);
    assert_eq!(urgency(Variant::U32(2)), Urgency::Critical);
}

#[test]
fn test_an_urgency_above_two_or_of_another_type_is_normal() {
    let urgency = |value| item(vec![("urgency", value)]).urgency();
    assert_eq!(urgency(Variant::U8(3)), Urgency::Normal);
    assert_eq!(urgency(Variant::from("2")), Urgency::Normal);
}

/// Whether a transient hint of `value` closes the entry when its time runs out.
fn closes_on_time(value: Variant<'static>) -> bool {
    let mut store = Store::new(std::time::Duration::from_secs(5));
    let start = Instant::now();
    store.notify(hinted(vec![("transient", value)]), Moment::new(0, start));
    let later = start
        .checked_add(std::time::Duration::from_secs(60))
        .unwrap();
    !store.expire(later).is_empty()
}

#[test]
fn test_transient_takes_a_boolean_or_an_integer() {
    assert!(closes_on_time(Variant::Bool(true)));
    assert!(closes_on_time(Variant::U8(1)));
    assert!(!closes_on_time(Variant::I32(0)));
    assert!(!closes_on_time(Variant::Bool(false)));
    assert!(!closes_on_time(Variant::from("true")));
}

/// Whether a resident hint of `value` keeps the entry after its action ran.
fn stays_after_its_action(hints: Hints) -> bool {
    let mut store = Store::new(std::time::Duration::from_secs(5));
    let offering = hinted(hints).with_actions(vec!["default".to_owned(), "Open".to_owned()]);
    let id = store.notify(offering, Moment::new(0, Instant::now())).id();
    store.invoke(id, "default") == Invoked::Ran(None)
}

#[test]
fn test_resident_takes_a_boolean_or_an_integer() {
    let stays = |value| stays_after_its_action(vec![("resident", value)]);
    assert!(stays(Variant::Bool(true)));
    assert!(stays(Variant::U8(1)));
    assert!(!stays(Variant::I32(0)));
    assert!(!stays(Variant::Bool(false)));
    assert!(!stays(Variant::from("true")));
    assert!(!stays_after_its_action(Vec::new()));
}

#[test]
fn test_a_value_reaches_the_entry_held_to_a_hundred() {
    let value = |value| item(vec![("value", value)]).value();
    assert_eq!(value(Variant::I32(40)), Some(40));
    assert_eq!(value(Variant::U64(u64::MAX)), Some(100));
    assert_eq!(value(Variant::I64(i64::MIN)), Some(0));
    assert_eq!(value(Variant::from("40")), None);
}

#[test]
fn test_each_tag_hint_alone_sets_the_tag() {
    let canonical = || vec![("x-canonical-private-synchronous", Variant::from("vol"))];
    let dunst = || vec![("x-dunst-stack-tag", Variant::from("vol"))];
    assert_eq!(entries(canonical(), canonical()), 1);
    assert_eq!(entries(dunst(), dunst()), 1);
}

#[test]
fn test_the_canonical_tag_wins_over_the_dunst_one() {
    let both = |canonical: &'static str, dunst: &'static str| {
        vec![
            ("x-dunst-stack-tag", Variant::from(dunst)),
            ("x-canonical-private-synchronous", Variant::from(canonical)),
        ]
    };
    assert_eq!(entries(both("a", "x"), both("a", "y")), 1);
    assert_eq!(entries(both("a", "x"), both("b", "x")), 2);
}

#[test]
fn test_a_tag_that_is_no_string_and_an_unknown_hint_change_nothing() {
    let odd = || vec![("x-dunst-stack-tag", Variant::U32(1))];
    assert_eq!(entries(odd(), odd()), 2);
    let unknown = vec![("category", Variant::from("email"))];
    assert_eq!(
        format!("{:?}", hinted(unknown)),
        format!("{:?}", Incoming::new(("mail", "new", "body")))
    );
}
