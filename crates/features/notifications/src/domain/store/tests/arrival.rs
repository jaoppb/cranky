//! New entries, their ids, and repeats.
use super::*;

#[test]
fn test_entries_are_listed_newest_first_with_cleaned_text() {
    let mut bench = Bench::new();
    assert_eq!(bench.send(Incoming::new(("a\tb", "c\nd", "<b>e</b>"))), 1);
    assert_eq!(bench.send_at(note("second"), 3).id(), 2);
    assert_eq!(bench.ids(), [2, 1]);
    let first = bench.item(1);
    assert_eq!(
        (first.app(), first.summary(), first.body()),
        ("a b", "c d", "e")
    );
    assert_eq!((first.count(), first.toast()), (1, Toast::Shown));
}

#[test]
fn test_new_entries_are_dated_and_unread() {
    let mut bench = Bench::new();
    bench.send(note("first"));
    bench.send_at(note("second"), 3);
    assert_eq!(bench.item(2).time(), 3);
    assert_eq!(bench.state().unread(), 2);
    assert_eq!(bench.state().available(), Service::Available);
}

#[test]
fn test_an_entry_is_published_with_its_urgency_actions_and_value() {
    let mut bench = Bench::new();
    let flat = vec!["default".to_owned(), "Open".to_owned()];
    let id = bench.send(critical("a").with_actions(flat).with_value(40));
    let item = bench.item(id);
    assert_eq!(item.urgency(), Urgency::Critical);
    assert_eq!(item.actions()[0].key(), "default");
    assert_eq!(item.value(), Some(40));
}

#[test]
fn test_a_value_is_held_between_0_and_100() {
    let mut bench = Bench::new();
    for (summary, sent, kept) in [("a", -5, 0), ("b", 250, 100), ("c", 40, 40)] {
        let id = bench.send(note(summary).with_value(sent));
        assert_eq!(bench.item(id).value(), Some(kept));
    }
    let none = bench.send(note("d"));
    assert_eq!(bench.item(none).value(), None);
}

#[test]
fn test_the_counter_wraps_past_0_and_skips_open_ids() {
    let mut bench = Bench::new();
    bench.send(note("one"));
    bench.store.next_id = u32::MAX;
    assert_eq!(bench.send(note("last")), u32::MAX);
    assert_eq!(bench.send(note("wrapped")), 2);
}

#[test]
fn test_an_equal_notification_is_counted_and_keeps_its_place() {
    let mut bench = Bench::new();
    let first = bench.send(note("a"));
    bench.send(note("b"));
    bench.expire(5);
    bench.store.apply(NotificationRequest::MarkRead);
    let again = bench.send_at(note("a"), 20);
    assert_eq!((again.id(), again.closes()), (first, [].as_slice()));
    let item = bench.item(first);
    assert_eq!((item.count(), item.time()), (2, 20));
    assert_eq!(item.toast(), Toast::Shown);
    assert_eq!(bench.deadline(), Some(Duration::from_secs(25)));
    assert_eq!((bench.ids(), bench.state().unread()), (vec![2, 1], 1));
}

#[test]
fn test_another_urgency_app_summary_or_body_is_not_a_repeat() {
    let mut bench = Bench::new();
    bench.send(note("a"));
    bench.send(critical("a"));
    bench.send(Incoming::new(("chat", "a", "body")));
    bench.send(note("b"));
    bench.send(Incoming::new(("mail", "a", "other")));
    assert_eq!(bench.ids(), [5, 4, 3, 2, 1]);
}

#[test]
fn test_text_equal_after_the_clean_up_is_a_repeat() {
    let mut bench = Bench::new();
    let first = bench.send(Incoming::new(("mail", "a\nb", "<i>x</i>")));
    assert_eq!(bench.send(Incoming::new(("mail", "a b", "x"))), first);
    assert_eq!(bench.item(first).count(), 2);
}

#[test]
fn test_a_repeat_takes_the_new_actions_value_timeout_lifetime_and_tag() {
    let mut bench = Bench::new();
    let id = bench.send(note("a").with_value(10));
    let flat = vec!["open".to_owned(), "Open".to_owned()];
    let newer = transient("a").with_actions(flat).with_value(20);
    bench.send(newer.with_expire_timeout(9000).with_tag("t".into()));
    let item = bench.item(id);
    assert_eq!((item.value(), item.actions().len()), (Some(20), 1));
    assert_eq!(bench.deadline(), Some(Duration::from_secs(9)));
    assert_eq!(bench.send(tagged("z", "t")), id);
    assert_eq!(bench.expire(5), []);
}

#[test]
fn test_the_newest_of_two_equal_entries_is_repeated() {
    let mut bench = Bench::new();
    let older = bench.send(note("a"));
    let newer = bench.send(note("b"));
    bench.send(note("a").with_replaces_id(newer));
    assert_eq!(bench.send(note("a")), newer);
    assert_eq!(bench.item(older).count(), 1);
}

#[test]
fn test_1000_notifications_leave_50_entries_with_distinct_ids() {
    let mut bench = Bench::new();
    let closed: usize = (0..1000)
        .map(|number| bench.send_at(note(&number.to_string()), 0).closes().len())
        .sum();
    let mut ids = bench.ids();
    assert_eq!((ids.len(), closed), (50, 950));
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 50);
}
