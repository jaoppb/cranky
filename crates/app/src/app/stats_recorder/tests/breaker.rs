//! A write that fails: one warning, a pause that doubles, and recovery once the path is usable.
use super::*;
use std::fs;

/// Makes the day's file a directory, which fails for any user, root included.
fn block(fixture: &Fixture) {
    fs::create_dir(fixture.day_file(NOON)).unwrap();
}

fn unblock(fixture: &Fixture) {
    fs::remove_dir(fixture.day_file(NOON)).unwrap();
}

fn failures(notices: &[Notice]) -> Vec<&Notice> {
    notices
        .iter()
        .filter(|notice| matches!(notice, Notice::WriteFailed { .. }))
        .collect()
}

#[test]
fn a_failed_write_warns_once_and_nothing_more_is_written_during_the_pause() {
    let mut fixture = Fixture::new("recorder-breaker-warn");
    fixture.configure(ENABLED, fixture.after(0));
    block(&fixture);
    fixture.pass("clock", ("DP-1", 3));

    let notices = fixture.tick(fixture.after(60));

    assert_eq!(failures(&notices).len(), 1, "{notices:?}");
    let Notice::WriteFailed { error, retry_in } = &notices[0] else {
        panic!("{notices:?}");
    };
    assert!(error.contains("stats-2026-12-20.jsonl"), "{error}");
    assert_eq!(*retry_in, Some(Duration::from_secs(60)));
    assert_eq!(fixture.recorder.wake_at(), Some(fixture.after(120).mono()));

    fixture.pass("clock", ("DP-1", 3));
    assert!(
        fixture.tick(fixture.after(100)).is_empty(),
        "paused: nothing read"
    );
    assert!(fixture.day_file(NOON).is_dir());
}

#[test]
fn each_failed_trial_doubles_the_wait_up_to_an_hour_without_another_warning() {
    let mut fixture = Fixture::new("recorder-breaker-double");
    fixture.configure(ENABLED, fixture.after(0));
    block(&fixture);
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after(60));

    let mut waits = Vec::new();
    for _ in 0..8 {
        let retry = fixture.recorder.wake_at().unwrap();
        let resumed = retry.duration_since(fixture.mono).as_secs();
        fixture.tick(fixture.after(resumed));
        fixture.pass("clock", ("DP-1", 3));
        let failing = fixture.after(resumed + 60);
        let notices = fixture.tick(failing);
        assert!(
            notices.is_empty(),
            "no warning on a failed trial: {notices:?}"
        );
        let next = fixture.recorder.wake_at().unwrap();
        waits.push(next.duration_since(failing.mono()).as_secs());
    }
    assert_eq!(waits, [120, 240, 480, 960, 1920, 3600, 3600, 3600]);
}

#[test]
fn it_recovers_after_the_wait_once_the_path_works_with_only_what_came_after() {
    let mut fixture = Fixture::new("recorder-breaker-recover");
    fixture.configure(ENABLED, fixture.after(0));
    block(&fixture);
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after(60));
    unblock(&fixture);

    fixture.pass("clock", ("DP-1", 100));
    fixture.tick(fixture.after(120));
    fixture.pass("clock", ("DP-1", 7));
    assert!(fixture.lines().is_empty(), "nothing about the outage");

    let notices = fixture.tick(fixture.after(180));

    assert_eq!(notices, [Notice::Recovered]);
    let lines = fixture.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["start"], NOON + 120);
    assert_eq!(
        lines[0]["monitors"]["DP-1"]["stages"]["script"]["total_us"],
        7000
    );
}

#[test]
fn an_idle_trial_stays_on_trial_and_the_first_line_closes_it() {
    let mut fixture = Fixture::new("recorder-breaker-idle");
    fixture.configure(ENABLED, fixture.after(0));
    block(&fixture);
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after(60));
    unblock(&fixture);
    fixture.tick(fixture.after(120));

    assert!(
        fixture.tick(fixture.after(180)).is_empty(),
        "idle: no line, no news"
    );
    fixture.pass("clock", ("DP-1", 3));
    assert_eq!(fixture.tick(fixture.after(240)), [Notice::Recovered]);
    fixture.pass("clock", ("DP-1", 3));
    assert!(
        fixture.tick(fixture.after(300)).is_empty(),
        "closed again: silent"
    );
}

#[test]
fn a_reload_with_recording_on_restarts_an_open_breaker_at_once() {
    let mut fixture = Fixture::new("recorder-breaker-reload");
    fixture.configure(ENABLED, fixture.after(0));
    block(&fixture);
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after(60));
    unblock(&fixture);
    fixture.pass("clock", ("DP-1", 50));

    fixture.configure(ENABLED, fixture.after(70));
    assert_eq!(fixture.recorder.wake_at(), Some(fixture.after(130).mono()));
    fixture.pass("clock", ("DP-1", 9));
    fixture.tick(fixture.after(130));

    let lines = fixture.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0]["monitors"]["DP-1"]["stages"]["script"]["total_us"],
        9000
    );

    fs::remove_file(fixture.day_file(NOON)).unwrap();
    block(&fixture);
    fixture.pass("clock", ("DP-1", 9));
    // A failure after the restart warns again.
    let notices = fixture.tick(fixture.after(190));
    assert_eq!(failures(&notices).len(), 1, "{notices:?}");
}

#[test]
fn stopping_while_open_writes_nothing_and_while_on_trial_does_not_warn() {
    let mut fixture = Fixture::new("recorder-breaker-stop");
    fixture.configure(ENABLED, fixture.after(0));
    block(&fixture);
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after(60));
    assert!(
        fixture.recorder.finish(fixture.after(70)).is_none(),
        "open: nothing"
    );

    let mut trial = Fixture::new("recorder-breaker-stop-trial");
    trial.configure(ENABLED, trial.after(0));
    block(&trial);
    trial.pass("clock", ("DP-1", 3));
    trial.tick(trial.after(60));
    trial.tick(trial.after(120));
    trial.pass("clock", ("DP-1", 3));
    let job = trial.recorder.finish(trial.after(130));
    let notices = trial.run(job, trial.after(130));
    assert!(
        notices.is_empty(),
        "a failure on trial is not reported: {notices:?}"
    );
}

#[test]
fn a_final_write_that_fails_while_closed_warns_without_a_pause() {
    let mut fixture = Fixture::new("recorder-breaker-final");
    fixture.configure(ENABLED, fixture.after(0));
    block(&fixture);
    fixture.pass("clock", ("DP-1", 3));

    let job = fixture.recorder.finish(fixture.after(30));
    let notices = fixture.run(job, fixture.after(30));

    assert_eq!(failures(&notices).len(), 1, "{notices:?}");
    let Notice::WriteFailed { retry_in, .. } = &notices[0] else {
        panic!("{notices:?}");
    };
    assert_eq!(*retry_in, None);
}
