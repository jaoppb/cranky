//! Replacing by id and by tag.
use super::*;
use crate::domain::pictures::Pictures;
use cranky_images::domain::picture::Picture;
use cranky_images::domain::shelf::PictureShelf;
use cranky_primitives::{BinaryData, Size};

#[test]
fn test_a_replace_by_id_keeps_the_id_and_the_place() {
    let mut bench = Bench::new();
    bench.send(note("a"));
    let middle = bench.send(note("b"));
    bench.send(note("c"));
    bench.send(note("b"));
    bench.expire(5);
    bench.store.apply(NotificationRequest::MarkRead);
    let sent = bench.send_at(note("new").with_replaces_id(middle), 30);
    assert_eq!((sent.id(), sent.closes()), (middle, [].as_slice()));
    assert_eq!(bench.ids(), [3, 2, 1]);
    let item = bench.item(middle);
    assert_eq!((item.summary(), item.time(), item.count()), ("new", 30, 1));
    assert_eq!(item.toast(), Toast::Shown);
    assert_eq!(bench.state().unread(), 1);
}

#[test]
fn test_a_tag_replaces_the_entry_of_the_same_app_only() {
    let mut bench = Bench::new();
    let first = bench.send(tagged("a", "t"));
    assert_eq!(bench.send(tagged("b", "t")), first);
    assert_eq!(bench.item(first).summary(), "b");
    let other = Incoming::new(("chat", "b", "body")).with_tag("t".into());
    assert_eq!(bench.send(other), 2);
    assert_eq!(bench.ids(), [2, 1]);
}

#[test]
fn test_a_closed_tagged_entry_is_not_found() {
    let mut bench = Bench::new();
    let first = bench.send(tagged("a", "t"));
    bench.store.close(first, CloseReason::Closed);
    assert_eq!(bench.send(tagged("b", "t")), 2);
    assert_eq!(bench.ids(), [2]);
}

#[test]
fn test_the_id_wins_over_the_tag_and_the_tagged_entry_closes() {
    let mut bench = Bench::new();
    let named = bench.send(note("a"));
    let holder = bench.send(tagged("b", "t"));
    let sent = bench.send_at(tagged("c", "t").with_replaces_id(named), 0);
    assert_eq!(
        (sent.id(), sent.closes()),
        (named, [expired(holder)].as_slice())
    );
    assert_eq!(bench.send(tagged("d", "t")), named);
    assert_eq!(bench.ids(), [named]);
}

#[test]
fn test_a_stale_id_with_nothing_matching_is_taken_by_a_new_entry() {
    let mut bench = Bench::new();
    bench.send(note("a"));
    assert_eq!(bench.send(note("b").with_replaces_id(3)), 3);
    assert_eq!(bench.ids(), [3, 1]);
    assert_eq!(bench.send(note("c")), 2);
    assert_eq!(bench.send(note("d")), 4);
}

#[test]
fn test_a_stale_id_counts_for_nothing_when_a_tag_or_a_repeat_matches() {
    let mut bench = Bench::new();
    let holder = bench.send(tagged("a", "t"));
    let plain = bench.send(note("b"));
    assert_eq!(bench.send(tagged("c", "t").with_replaces_id(9)), holder);
    assert_eq!(bench.send(note("b").with_replaces_id(9)), plain);
    assert_eq!(bench.item(plain).count(), 2);
    assert_eq!(bench.ids(), [plain, holder]);
}

#[test]
fn test_an_empty_tag_and_one_over_256_bytes_replace_nothing() {
    let mut bench = Bench::new();
    let long = "t".repeat(257);
    for tag in ["", long.as_str()] {
        bench.send(tagged("a", tag));
        bench.send(tagged("b", tag));
        bench.store.close_all(CloseReason::Closed);
    }
    let whole = "t".repeat(256);
    let first = bench.send(tagged("a", &whole));
    assert_eq!(bench.send(tagged("b", &whole)), first);
}

#[test]
fn test_30_replaces_of_one_entry_count_as_one_unread() {
    let mut bench = Bench::new();
    for number in 0..30 {
        bench.send(tagged(&number.to_string(), "t"));
    }
    assert_eq!(bench.state().unread(), 1);
}

#[test]
fn test_a_replace_takes_the_new_pictures_or_none_and_lets_the_old_go() {
    let shelf = PictureShelf::default();
    let mut bench = Bench::new();
    let id = bench.send(note("a").with_pictures(pictured(&shelf, 1)));
    let first = bench.item(id).image().map(str::to_owned);
    bench.send(
        note("b")
            .with_replaces_id(id)
            .with_pictures(pictured(&shelf, 2)),
    );
    assert_ne!(bench.item(id).image().map(str::to_owned), first);
    assert_eq!(shelf.len(), 1);
    bench.send(note("c").with_replaces_id(id));
    assert_eq!(bench.item(id).image(), None);
    assert!(shelf.is_empty());
}

/// A content picture of one pixel of `shade`, held in `shelf`.
fn pictured(shelf: &PictureShelf, shade: u8) -> Pictures {
    let data = BinaryData::new(vec![shade; 4]);
    let held = shelf.hold(Picture::new(data, Size::new(1, 1)));
    Pictures::new(Some(held), None)
}
