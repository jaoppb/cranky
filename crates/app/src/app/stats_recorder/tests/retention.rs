//! Retention: the newest 30 dated files stay, today's among them, and nothing else is touched.
use super::*;
use crate::app::stats_recorder::retention::prune;
use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::time::SystemTime;

fn name_of(days_ago: i64) -> String {
    let date = UtcDate::from_unix_secs(NOON.saturating_sub(days_ago.saturating_mul(86_400)));
    format!("stats-{date}.jsonl")
}

/// Thirty-five dated files from today back, with modification times in no relation to their
/// dates, and the bystanders that must survive; `with_today` says whether today's is among them.
fn populate(fixture: &Fixture, today: Today) {
    let first = match today {
        Today::OnDisk => 0,
        Today::Missing => 1,
    };
    for (turn, days_ago) in (first..35).enumerate() {
        let path = fixture.directory.join(name_of(days_ago));
        let file = File::create(path).unwrap();
        let shuffled = u64::try_from(turn.saturating_mul(7919).rem_euclid(35)).unwrap();
        let modified = SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(shuffled));
        file.set_modified(modified.unwrap()).unwrap();
    }
    for bystander in [
        "stats-notes.jsonl",
        "stats-2026-13-01.jsonl",
        "cranky.log.2026-01-01",
    ] {
        fs::write(fixture.directory.join(bystander), "keep").unwrap();
    }
    fs::write(fixture.directory.join("elsewhere"), "target").unwrap();
    symlink("elsewhere", fixture.directory.join(name_of(40))).unwrap();
    fs::create_dir(fixture.directory.join(name_of(41))).unwrap();
}

#[derive(Clone, Copy)]
enum Today {
    OnDisk,
    Missing,
}

fn dated(fixture: &Fixture) -> Vec<String> {
    fixture
        .names()
        .into_iter()
        .filter(|name| name.starts_with("stats-2026-1") && !name.contains("notes"))
        .filter(|name| !name.contains("13-01"))
        .filter(|name| {
            let kind = fs::symlink_metadata(fixture.directory.join(name)).unwrap();
            kind.file_type().is_file()
        })
        .collect()
}

fn today() -> UtcDate {
    UtcDate::from_unix_secs(NOON)
}

#[test]
fn only_today_and_the_newest_twenty_nine_others_stay() {
    let fixture = Fixture::new("recorder-retention");
    populate(&fixture, Today::OnDisk);

    prune(&fixture.directory, today()).unwrap();

    let kept = dated(&fixture);
    assert_eq!(kept.len(), 30, "{kept:?}");
    let expected: Vec<String> = {
        let mut names: Vec<String> = (0..30).map(name_of).collect();
        names.sort();
        names
    };
    assert_eq!(kept, expected);
}

#[test]
fn without_todays_file_on_disk_twenty_nine_stay() {
    let fixture = Fixture::new("recorder-retention-missing");
    populate(&fixture, Today::Missing);

    prune(&fixture.directory, today()).unwrap();

    let kept = dated(&fixture);
    assert_eq!(kept.len(), 29, "{kept:?}");
    assert!(kept.contains(&name_of(1)) && kept.contains(&name_of(29)));
    assert!(!kept.contains(&name_of(30)));
}

#[test]
fn what_is_not_a_regular_dated_file_survives() {
    let fixture = Fixture::new("recorder-retention-bystanders");
    populate(&fixture, Today::OnDisk);

    prune(&fixture.directory, today()).unwrap();

    let names = fixture.names();
    for survivor in [
        "stats-notes.jsonl",
        "stats-2026-13-01.jsonl",
        "cranky.log.2026-01-01",
        "elsewhere",
    ] {
        assert!(
            names.contains(&survivor.to_owned()),
            "{survivor}: {names:?}"
        );
    }
    let link = fixture.directory.join(name_of(40));
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert!(fixture.directory.join(name_of(41)).is_dir());
    assert_eq!(
        fs::read_to_string(fixture.directory.join("elsewhere")).unwrap(),
        "target"
    );
}

#[test]
fn a_name_counts_only_when_all_of_it_is_a_date() {
    let fixture = Fixture::new("recorder-retention-names");
    let odd = [
        "stats-2026-12-20.jsonl.bak",
        "stats-2026-12-20.json",
        "stats-2026-1-20.jsonl",
        "stats-2026-00-10.jsonl",
        "stats-2026-12-32.jsonl",
        "stats-2026-12-00.jsonl",
        "stats-+026-12-20.jsonl",
        "xstats-2026-01-01.jsonl",
        "stats-2026-01-01-01.jsonl",
    ];
    for name in odd {
        fs::write(fixture.directory.join(name), "").unwrap();
    }
    populate(&fixture, Today::OnDisk);

    prune(&fixture.directory, today()).unwrap();

    let names = fixture.names();
    for name in odd {
        assert!(names.contains(&name.to_owned()), "{name} was deleted");
    }
}

#[test]
fn an_unreadable_directory_is_an_error_not_a_panic() {
    let fixture = Fixture::new("recorder-retention-missing-dir");
    let error = prune(&fixture.directory.join("nowhere"), today()).unwrap_err();
    assert!(error.contains("nowhere"), "{error}");
}

#[test]
fn recording_that_starts_prunes_and_a_day_change_on_a_tick_prunes_again() {
    let mut fixture = Fixture::new("recorder-retention-tick");
    populate(&fixture, Today::OnDisk);
    assert_eq!(dated(&fixture).len(), 35);

    fixture.configure(ENABLED, fixture.after(0));
    assert_eq!(dated(&fixture).len(), 30, "at the start");

    // A file of an older day appears, and the next tick is on the same day: it stays.
    fs::write(fixture.directory.join(name_of(50)), "").unwrap();
    fixture.pass("clock", ("DP-1", 3));
    fixture.tick(fixture.after(60));
    assert!(fixture.directory.join(name_of(50)).exists());

    // The first tick after midnight prunes: tomorrow is the new today.
    let after_midnight = 12 * 3600 + 1;
    fixture.tick(fixture.after(after_midnight));
    assert!(!fixture.directory.join(name_of(50)).exists());
    assert!(
        !fixture.directory.join(name_of(29)).exists(),
        "the 30th is now the 31st"
    );
    assert!(fixture.directory.join(name_of(28)).exists());
}
