//! What each hint does to the entry the store makes of a notification.
use std::collections::HashMap;
use std::time::Instant;

use cranky_events::state::notifications::{NotificationItem, Urgency};
use zbus::Variant;
use zbus::wire::{LE, serialized::Context, to_bytes};

use super::{Hint, applied, sources};
use crate::adapters::pictures::Source;
use crate::domain::incoming::Incoming;
use crate::domain::moment::Moment;
use crate::domain::store::{Invoked, Store};

type Hints = Vec<(&'static str, Variant<'static>)>;

/// `hints` as they arrive: written as `a{sv}` and read back.
fn map(hints: Hints) -> HashMap<String, Hint> {
    let sent: HashMap<&str, Variant<'static>> = hints.into_iter().collect();
    let bytes = to_bytes(Context::new(LE, 0), &sent).unwrap();
    bytes.deserialize().unwrap().0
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

fn pixels(width: i32, data: Vec<u8>) -> Variant<'static> {
    Variant::from(zbus::Structure::from((
        width, 1_i32, 3_i32, false, 8_i32, 3_i32, data,
    )))
}

/// The kinds of `found`, in order, with what names them.
fn kinds(found: &[Source]) -> Vec<String> {
    found
        .iter()
        .map(|source| match source {
            Source::Pixels(pixels) => format!("pixels {}", pixels.picture().is_ok()),
            Source::File(path) => format!("file {}", path.display()),
            Source::Name(name) => format!("name {name}"),
        })
        .collect()
}

#[test]
fn test_the_image_hints_are_tried_in_their_order_and_the_bytes_arrive() {
    let mut hints = map(vec![
        ("image_path", Variant::from("face")),
        ("image-path", Variant::from("file:///tmp/a%20b.png")),
        ("image_data", pixels(2, vec![0; 3])),
        ("image-data", pixels(1, vec![1, 2, 3])),
    ]);
    let found = sources("", &mut hints);
    assert_eq!(
        kinds(&found.image),
        [
            "pixels true",
            "pixels false",
            "file /tmp/a b.png",
            "name face"
        ]
    );
    assert!(found.icon.is_empty());
}

#[test]
fn test_the_icon_comes_from_app_icon_then_icon_data_then_the_desktop_entry() {
    let mut hints = map(vec![
        ("desktop-entry", Variant::from("org.mail")),
        ("icon_data", pixels(1, vec![1, 2, 3])),
    ]);
    let found = sources("/usr/share/a.png", &mut hints);
    assert_eq!(
        kinds(&found.icon),
        ["file /usr/share/a.png", "pixels true", "name org.mail"]
    );
}

#[test]
fn test_other_schemes_and_relative_paths_are_refused() {
    for refused in [
        "https://example.org/a.png",
        "http://x",
        "data:image/png;base64,AA",
        "file://host/a.png",
        "images/a.png",
        "../a.png",
        "",
    ] {
        let mut hints = map(vec![
            ("image-path", Variant::from(refused)),
            ("desktop-entry", Variant::from(refused)),
        ]);
        let found = sources(refused, &mut hints);
        assert!(found.image.is_empty() && found.icon.is_empty(), "{refused}");
    }
}

#[test]
fn test_a_hint_of_a_type_cranky_does_not_read_is_taken_and_ignored() {
    let list = Variant::from(zbus::Array::from(vec!["a", "b"]));
    let hints = map(vec![("image-data", list), ("urgency", Variant::U8(2))]);
    assert_eq!(hints.get("image-data"), Some(&Hint::Other));
    assert_eq!(hints.get("urgency"), Some(&Hint::Integer(2)));
}

#[test]
fn test_no_debug_output_of_a_hint_prints_what_it_holds() {
    let hints = map(vec![("image-path", Variant::from("/home/zzz/secret.png"))]);
    let printed = format!("{hints:?}");
    assert!(!printed.contains("secret"), "{printed}");
}
