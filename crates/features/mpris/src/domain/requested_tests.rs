use std::time::Duration;

use tokio::time::Instant;

use super::requested::{Motion, Quantity, Requested, Sample};

fn position() -> (String, Quantity) {
    ("vlc".to_string(), Quantity::Position)
}

fn volume() -> (String, Quantity) {
    ("vlc".to_string(), Quantity::Volume)
}

fn later(start: Instant, millis: u64) -> Instant {
    start.checked_add(Duration::from_millis(millis)).unwrap()
}

#[test]
fn a_report_without_a_request_is_shown_as_it_is() {
    let mut requested = Requested::default();
    let report = Sample::new(12.0, Instant::now());
    let shown = requested.report(&position(), (report, Motion::Still));
    assert!((shown - 12.0).abs() < 1e-9);
}

#[test]
fn an_old_report_shows_the_target_until_one_is_near_it() {
    let (mut requested, start) = (Requested::default(), Instant::now());
    requested.request(position(), (Sample::new(10.0, start), 100.0));
    let old = Sample::new(10.4, later(start, 400));
    let shown = requested.report(&position(), (old, Motion::Advancing));
    assert!((shown - 100.0).abs() < 1e-9, "{shown}");
    let done = Sample::new(101.0, later(start, 900));
    let shown = requested.report(&position(), (done, Motion::Advancing));
    assert!((shown - 101.0).abs() < 1e-9, "{shown}");
}

/// A one-second step is inside the tolerance, so nearness alone would take the old report.
#[test]
fn a_step_smaller_than_the_tolerance_still_ignores_the_old_report() {
    let (mut requested, start) = (Requested::default(), Instant::now());
    requested.request(position(), (Sample::new(10.0, start), 11.0));
    let old = Sample::new(10.0, later(start, 500));
    let shown = requested.report(&position(), (old, Motion::Still));
    assert!((shown - 11.0).abs() < 1e-9, "{shown}");
}

#[test]
fn a_report_far_past_a_playing_target_is_not_the_request_done() {
    let (mut requested, start) = (Requested::default(), Instant::now());
    requested.request(position(), (Sample::new(100.0, start), 10.0));
    let old = Sample::new(101.0, later(start, 1000));
    let shown = requested.report(&position(), (old, Motion::Advancing));
    assert!((shown - 10.0).abs() < 1e-9, "{shown}");
}

#[test]
fn giving_up_returns_the_latest_report_and_ends_the_request() {
    let (mut requested, start) = (Requested::default(), Instant::now());
    let serial = requested.request(position(), (Sample::new(10.0, start), 100.0));
    let old = Sample::new(12.0, later(start, 1500));
    requested.report(&position(), (old, Motion::Still));
    assert_eq!(requested.give_up(&position(), serial), Some(12.0));
    assert_eq!(requested.give_up(&position(), serial), None);
}

#[test]
fn a_replaced_request_cannot_be_given_up_and_the_first_report_is_kept() {
    let (mut requested, start) = (Requested::default(), Instant::now());
    let first = requested.request(volume(), (Sample::new(0.5, start), 0.55));
    let second = requested.request(volume(), (Sample::new(0.55, start), 0.6));
    assert_eq!(requested.give_up(&volume(), first), None);
    assert_eq!(requested.give_up(&volume(), second), Some(0.5));
}

#[test]
fn a_volume_must_be_nearly_exact() {
    let (mut requested, start) = (Requested::default(), Instant::now());
    requested.request(volume(), (Sample::new(0.5, start), 0.55));
    let shown = requested.report(&volume(), (Sample::new(0.52, start), Motion::Still));
    assert!((shown - 0.55).abs() < 1e-9, "{shown}");
    let shown = requested.report(&volume(), (Sample::new(0.549, start), Motion::Still));
    assert!((shown - 0.549).abs() < 1e-9, "{shown}");
}
