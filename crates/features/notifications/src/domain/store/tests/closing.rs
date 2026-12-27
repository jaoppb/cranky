//! Closing, clearing, reading and what each reason is.
use super::*;

#[test]
fn test_each_close_reason_has_its_number() {
    assert_eq!(CloseReason::Expired.number(), 1);
    assert_eq!(CloseReason::Dismissed.number(), 2);
    assert_eq!(CloseReason::Closed.number(), 3);
}

#[test]
fn test_a_dismiss_and_an_asked_close_report_their_reasons() {
    let mut bench = Bench::new();
    let first = bench.send(note("a"));
    let second = bench.send(note("b"));
    let closes = bench.store.apply(NotificationRequest::Dismiss(first));
    assert_eq!(closes, [dismissed(first)]);
    let close = bench.store.close(second, CloseReason::Closed).unwrap();
    assert_eq!((close.id(), close.reason()), (second, CloseReason::Closed));
    assert_eq!(bench.ids(), Vec::<u32>::new());
}

#[test]
fn test_an_id_that_is_not_open_changes_nothing() {
    let mut bench = Bench::new();
    bench.send(note("a"));
    let before = bench.state();
    assert_eq!(bench.store.apply(NotificationRequest::Dismiss(9)), []);
    assert_eq!(bench.store.close(9, CloseReason::Closed), None);
    assert_eq!(bench.state(), before);
}

#[test]
fn test_a_clear_closes_every_entry_critical_ones_included() {
    let mut bench = Bench::new();
    bench.send(note("a"));
    bench.send(critical("b"));
    let closes = bench.store.apply(NotificationRequest::Clear);
    assert_eq!(closes, [dismissed(1), dismissed(2)]);
    assert_eq!((bench.state().unread(), bench.deadline()), (0, None));
    assert_eq!(bench.ids(), Vec::<u32>::new());
}

#[test]
fn test_urgent_counts_only_the_critical_entries_not_seen_yet() {
    let mut bench = Bench::new();
    bench.send(critical("fire"));
    bench.send(note("mail"));
    assert_eq!((bench.state().unread(), bench.state().urgent()), (2, 1));
    bench.store.apply(NotificationRequest::MarkRead);
    assert_eq!(bench.state().urgent(), 0);
}

#[test]
fn test_mark_read_and_a_dismiss_lower_the_unread_number() {
    let mut bench = Bench::new();
    let first = bench.send(note("a"));
    bench.send(note("b"));
    bench.store.apply(NotificationRequest::Dismiss(first));
    assert_eq!(bench.state().unread(), 1);
    bench.store.apply(NotificationRequest::MarkRead);
    assert_eq!(bench.state().unread(), 0);
    assert_eq!(bench.toast(2), Toast::Shown);
}

#[test]
fn test_no_debug_output_prints_notification_text() {
    let mut bench = Bench::new();
    let flat = vec!["zkey".to_owned(), "zlabel".to_owned()];
    let incoming = Incoming::new(("zapp", "zsummary", "zbody"))
        .with_actions(flat)
        .with_tag("ztag".into());
    bench.send(incoming.clone());
    let printed = format!("{:?} {incoming:?} {:?}", bench.store, bench.state());
    for secret in ["zapp", "zsummary", "zbody", "ztag", "zkey", "zlabel"] {
        assert!(!printed.contains(secret), "{secret} in {printed}");
    }
    assert!(
        printed.contains("Store { entries: [Entry { id: 1"),
        "{printed}"
    );
}
