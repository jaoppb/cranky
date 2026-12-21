//! The work a job does on a blocking worker, starting from the state directory of an instance.
use super::*;
use crate::app::stats_recorder::task::work_in;

#[test]
fn a_state_directory_that_cannot_be_made_is_a_failed_write_not_a_panic() {
    let home = TestHome::new("recorder-task-state");
    let env = home
        .fresh_env()
        .with_instance(cranky_env::domain::InstanceName::parse("blocked").unwrap());
    std::fs::create_dir_all(env.state_root()).unwrap();
    std::fs::write(env.state_dir(), "").unwrap();
    let fixture = Fixture::new("recorder-task-state-core");
    fixture.pass("clock", ("DP-1", 3));
    let mut recorder = Recorder::new(Arc::clone(&fixture.table));
    recorder.configure(config(ENABLED), fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));
    let job = recorder.tick(fixture.after(60)).unwrap();

    let report = work_in(&env, &job);

    assert!(report.failure.is_some());
    assert_eq!(report.written, 0);
}

#[test]
fn a_usable_state_directory_gets_the_line() {
    let home = TestHome::new("recorder-task-usable");
    let env = home.fresh_env();
    let fixture = Fixture::new("recorder-task-usable-core");
    let mut recorder = Recorder::new(Arc::clone(&fixture.table));
    recorder.configure(config(ENABLED), fixture.after(0));
    fixture.pass("clock", ("DP-1", 3));
    let job = recorder.tick(fixture.after(60)).unwrap();

    let report = work_in(&env, &job);

    assert_eq!(report.failure, None);
    assert_eq!(report.written, 1);
    let day = UtcDate::from_unix_secs(NOON);
    assert!(env.state_dir().join(format!("stats-{day}.jsonl")).is_file());
}
