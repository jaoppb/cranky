//! The limit of 50 entries.
use super::*;

/// Sends `count` notifications of `urgency` that differ from each other.
fn fill(bench: &mut Bench, count: u32, urgency: Urgency) {
    for number in 0..count {
        bench.send(note(&format!("{urgency:?}{number}")).with_urgency(urgency));
    }
}

#[test]
fn test_the_oldest_non_critical_entry_makes_room() {
    let mut bench = Bench::new();
    fill(&mut bench, 1, Urgency::Critical);
    fill(&mut bench, 49, Urgency::Normal);
    let sent = bench.send_at(note("new"), 0);
    assert_eq!(sent.closes(), [expired(2)]);
    let ids = bench.ids();
    assert_eq!(ids.len(), 50);
    assert!(ids.contains(&1) && ids.contains(&sent.id()));
}

#[test]
fn test_the_oldest_critical_entry_makes_room_when_all_are_critical() {
    let mut bench = Bench::new();
    fill(&mut bench, 50, Urgency::Critical);
    let sent = bench.send_at(note("new"), 0);
    assert_eq!(sent.closes(), [expired(1)]);
    assert_eq!(bench.ids().first(), Some(&sent.id()));
    assert_eq!(bench.ids().len(), 50);
}

#[test]
fn test_a_replace_and_a_repeat_drop_nothing() {
    let mut bench = Bench::new();
    fill(&mut bench, 50, Urgency::Normal);
    let replaced = bench.send_at(note("new").with_replaces_id(1), 0);
    let repeated = bench.send_at(note("Normal1"), 0);
    assert_eq!(
        (replaced.closes(), repeated.closes()),
        ([].as_slice(), [].as_slice())
    );
    assert_eq!(bench.ids().len(), 50);
}
