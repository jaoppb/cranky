//! A configuration reload: what each change of `[stats]` writes.
use super::*;

#[test]
fn nothing_is_created_and_nothing_deleted_while_recording_is_off() {
    let mut fixture = Fixture::new("recorder-off");
    for day in 1..=35_i64 {
        let old = fixture.day_file(NOON.saturating_sub(day.saturating_mul(86_400)));
        std::fs::write(old, "{}\n").unwrap();
    }
    let before = fixture.names();

    assert_eq!(fixture.configure(DISABLED, fixture.after(0)), Vec::new());
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after(60));
    fixture.pass("clock", ("DP-1", 3));
    fixture.configure(DISABLED, fixture.after(90));
    fixture.tick(fixture.after(120));
    assert!(fixture.recorder.finish(fixture.after(130)).is_none());

    assert_eq!(fixture.names(), before);
    assert_eq!(before.len(), 35);
    assert!(fixture.recorder.wake_at().is_none());
}

#[test]
fn enabling_mid_run_writes_only_what_happened_after() {
    let mut fixture = Fixture::new("recorder-enable");
    fixture.pass("clock", ("DP-1", 3));
    fixture.configure(DISABLED, fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));

    fixture.configure(ENABLED, fixture.after(30));
    fixture.pass("clock", ("DP-1", 7));
    fixture.tick(fixture.after(90));

    let lines = fixture.lines();
    assert_eq!(lines.len(), 1);
    let script = &lines[0]["monitors"]["DP-1"]["stages"]["script"];
    assert_eq!(
        (script["count"].as_u64(), script["total_us"].as_u64()),
        (Some(1), Some(7000))
    );
    assert_eq!(lines[0]["start"], NOON + 30);
}

#[test]
fn disabling_writes_the_partial_interval_and_then_nothing() {
    let mut fixture = Fixture::new("recorder-disable");
    fixture.configure(ENABLED, fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after(60));
    fixture.pass("clock", ("DP-1", 4));

    fixture.configure(DISABLED, fixture.after(80));
    let written = fixture.lines();
    assert_eq!(written.len(), 2);
    assert_eq!(written[1]["interval_s"], 20);
    assert_eq!(
        written[1]["monitors"]["DP-1"]["stages"]["script"]["total_us"],
        4000
    );

    fixture.pass("clock", ("DP-1", 5));
    fixture.tick(fixture.after(140));
    fixture.tick(fixture.after(200));
    assert_eq!(fixture.lines().len(), 2);
    assert!(fixture.recorder.wake_at().is_none());
}

#[test]
fn a_new_interval_writes_the_partial_one_and_restarts_the_timer() {
    let mut fixture = Fixture::new("recorder-interval");
    fixture.configure(ENABLED, fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));

    fixture.configure(ENABLED_30, fixture.after(20));
    assert_eq!(fixture.lines().len(), 1, "the partial interval");
    assert_eq!(fixture.lines()[0]["interval_s"], 20);
    assert_eq!(fixture.recorder.wake_at(), Some(fixture.after(50).mono()));

    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after(50));
    assert_eq!(fixture.lines()[1]["start"], NOON + 20);
    assert_eq!(fixture.lines()[1]["interval_s"], 30);
}

#[test]
fn an_unchanged_table_does_nothing_at_all() {
    let mut fixture = Fixture::new("recorder-unchanged");
    fixture.configure(ENABLED, fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));
    let due = fixture.recorder.wake_at();

    let notices = fixture.configure(ENABLED, fixture.after(20));

    assert_eq!(notices, Vec::new());
    assert!(fixture.lines().is_empty(), "no line");
    assert_eq!(fixture.recorder.wake_at(), due, "the timer did not restart");
}

#[test]
fn the_shutdown_point_writes_the_partial_interval() {
    let mut fixture = Fixture::new("recorder-finish");
    fixture.configure(ENABLED, fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));

    let job = fixture.recorder.finish(fixture.after(25));
    fixture.run(job, fixture.after(25));

    let lines = fixture.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["interval_s"], 25);
    assert!(
        fixture.recorder.finish(fixture.after(26)).is_none(),
        "finished once"
    );
}
