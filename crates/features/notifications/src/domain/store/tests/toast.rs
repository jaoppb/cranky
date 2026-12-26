//! Deadlines, transient and critical entries, and do not disturb.
use super::*;

fn timeout_of(milliseconds: i32) -> Option<Duration> {
    let mut bench = Bench::new();
    bench.send(note("a").with_expire_timeout(milliseconds));
    bench.deadline()
}

fn dnd(bench: &mut Bench, dnd: DoNotDisturb) {
    bench.store.apply(NotificationRequest::SetDnd(dnd));
}

#[test]
fn test_a_timeout_is_the_default_never_or_held_between_1_and_60_seconds() {
    assert_eq!(timeout_of(-1), Some(DEFAULT));
    assert_eq!(timeout_of(-7), Some(DEFAULT));
    assert_eq!(timeout_of(0), None);
    assert_eq!(timeout_of(1), Some(Duration::from_secs(1)));
    assert_eq!(timeout_of(2500), Some(Duration::from_millis(2500)));
    assert_eq!(timeout_of(3_600_000), Some(Duration::from_secs(60)));
}

#[test]
fn test_a_changed_default_applies_to_what_arrives_after_it() {
    let mut bench = Bench::new();
    bench.send(note("a"));
    bench.store.set_default_timeout(Duration::from_secs(9));
    assert_eq!(bench.deadline(), Some(DEFAULT));
    bench.send(note("b"));
    bench.expire(5);
    assert_eq!(bench.deadline(), Some(Duration::from_secs(9)));
}

#[test]
fn test_a_toast_that_runs_out_hides_and_stays_in_the_list() {
    let mut bench = Bench::new();
    let id = bench.send(note("a"));
    assert_eq!(bench.expire(4), []);
    assert_eq!(bench.toast(id), Toast::Shown);
    assert_eq!(bench.expire(5), []);
    assert_eq!(bench.toast(id), Toast::Hidden);
    assert_eq!((bench.ids(), bench.deadline()), (vec![id], None));
}

#[test]
fn test_a_transient_entry_closes_when_its_time_is_up() {
    let mut bench = Bench::new();
    let id = bench.send(transient("a"));
    assert_eq!(bench.expire(4), []);
    assert_eq!(bench.expire(5), [expired(id)]);
    assert_eq!(bench.ids(), Vec::<u32>::new());
}

#[test]
fn test_a_transient_entry_with_no_time_to_run_out_stays() {
    let mut bench = Bench::new();
    bench.send(transient("a").with_expire_timeout(0));
    bench.send(transient("b").with_urgency(Urgency::Critical));
    assert_eq!(bench.deadline(), None);
    assert_eq!(bench.expire(3600), []);
    assert_eq!(bench.ids(), [2, 1]);
}

#[test]
fn test_a_critical_entry_has_no_deadline_and_shows_under_do_not_disturb() {
    let mut bench = Bench::new();
    dnd(&mut bench, DoNotDisturb::Active);
    let id = bench.send(critical("a").with_expire_timeout(2000));
    assert_eq!(bench.toast(id), Toast::Shown);
    assert_eq!(bench.deadline(), None);
}

#[test]
fn test_an_arrival_under_do_not_disturb_is_listed_without_a_toast() {
    let mut bench = Bench::new();
    dnd(&mut bench, DoNotDisturb::Active);
    let id = bench.send(note("a"));
    assert_eq!(bench.toast(id), Toast::Hidden);
    assert_eq!((bench.state().unread(), bench.deadline()), (1, None));
}

#[test]
fn test_a_transient_arrival_under_do_not_disturb_closes_at_its_deadline() {
    let mut bench = Bench::new();
    dnd(&mut bench, DoNotDisturb::Active);
    let id = bench.send(transient("a"));
    assert_eq!(bench.toast(id), Toast::Hidden);
    assert_eq!(bench.expire(5), [expired(id)]);
}

#[test]
fn test_do_not_disturb_hides_the_toasts_but_critical_ones_for_good() {
    let mut bench = Bench::new();
    let plain = bench.send(note("a"));
    let urgent = bench.send(critical("b"));
    dnd(&mut bench, DoNotDisturb::Active);
    assert_eq!(bench.toast(plain), Toast::Hidden);
    assert_eq!(bench.toast(urgent), Toast::Shown);
    assert_eq!(bench.deadline(), None);
    dnd(&mut bench, DoNotDisturb::Inactive);
    assert_eq!(bench.toast(plain), Toast::Hidden);
}

#[test]
fn test_a_transient_entry_held_back_keeps_its_time() {
    let mut bench = Bench::new();
    let id = bench.send(transient("a"));
    dnd(&mut bench, DoNotDisturb::Active);
    assert_eq!(bench.deadline(), Some(DEFAULT));
    assert_eq!(bench.expire(5), [expired(id)]);
}

#[test]
fn test_do_not_disturb_is_set_and_toggled() {
    let mut bench = Bench::new();
    for expected in [DoNotDisturb::Active, DoNotDisturb::Inactive] {
        bench.store.apply(NotificationRequest::ToggleDnd);
        assert_eq!(bench.state().dnd(), expected);
    }
    dnd(&mut bench, DoNotDisturb::Active);
    dnd(&mut bench, DoNotDisturb::Active);
    assert_eq!(bench.state().dnd(), DoNotDisturb::Active);
}
