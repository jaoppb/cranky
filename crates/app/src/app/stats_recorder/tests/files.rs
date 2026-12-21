//! The file side: the open, the repair of a cut line, and what is refused.
use super::*;
use crate::app::stats_recorder::files::{FileError, append};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

const LINE: &str = "{\"v\":1}\n";

fn date() -> UtcDate {
    UtcDate::from_unix_secs(NOON)
}

fn lines(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

#[test]
fn a_new_file_is_private_and_holds_the_lines() {
    let fixture = Fixture::new("recorder-file-new");
    append(&fixture.directory, date(), &lines(&[LINE, LINE])).unwrap();

    let path = fixture.day_file(NOON);
    assert_eq!(fs::read_to_string(&path).unwrap(), format!("{LINE}{LINE}"));
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn a_file_cut_in_the_middle_of_a_line_gets_a_newline_before_the_next_line() {
    let fixture = Fixture::new("recorder-file-cut");
    fs::write(fixture.day_file(NOON), "{\"v\":1,\"sta").unwrap();

    append(&fixture.directory, date(), &lines(&[LINE])).unwrap();

    let text = fs::read_to_string(fixture.day_file(NOON)).unwrap();
    assert_eq!(text, format!("{{\"v\":1,\"sta\n{LINE}"));
}

#[test]
fn a_file_that_ends_in_a_newline_or_is_empty_gets_no_blank_line() {
    let fixture = Fixture::new("recorder-file-clean");
    fs::write(fixture.day_file(NOON), LINE).unwrap();
    append(&fixture.directory, date(), &lines(&[LINE])).unwrap();
    assert_eq!(
        fs::read_to_string(fixture.day_file(NOON)).unwrap(),
        format!("{LINE}{LINE}")
    );

    let empty = Fixture::new("recorder-file-empty");
    fs::write(empty.day_file(NOON), "").unwrap();
    append(&empty.directory, date(), &lines(&[LINE])).unwrap();
    assert_eq!(fs::read_to_string(empty.day_file(NOON)).unwrap(), LINE);
}

#[test]
fn a_symlink_at_the_name_is_refused_and_its_target_untouched() {
    let fixture = Fixture::new("recorder-file-symlink");
    let target = fixture.directory.join("target");
    fs::write(&target, "before").unwrap();
    symlink(&target, fixture.day_file(NOON)).unwrap();

    let error = append(&fixture.directory, date(), &lines(&[LINE])).unwrap_err();

    assert!(matches!(error, FileError::Open { .. }), "{error}");
    assert_eq!(fs::read_to_string(target).unwrap(), "before");
}

#[test]
fn a_fifo_at_the_name_is_refused_without_hanging() {
    let fixture = Fixture::new("recorder-file-fifo");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        fixture.day_file(NOON),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        0,
    )
    .unwrap();

    let error = append(&fixture.directory, date(), &lines(&[LINE])).unwrap_err();

    assert!(matches!(error, FileError::NotRegular(_)), "{error}");
}

#[test]
fn a_directory_at_the_name_is_a_write_failure() {
    let fixture = Fixture::new("recorder-file-directory");
    fs::create_dir(fixture.day_file(NOON)).unwrap();

    assert!(append(&fixture.directory, date(), &lines(&[LINE])).is_err());
}

#[test]
fn a_file_deleted_between_two_ticks_is_made_again_by_the_next_line() {
    let fixture = Fixture::new("recorder-file-deleted");
    append(&fixture.directory, date(), &lines(&[LINE])).unwrap();
    fs::remove_file(fixture.day_file(NOON)).unwrap();

    append(&fixture.directory, date(), &lines(&[LINE])).unwrap();

    assert_eq!(fs::read_to_string(fixture.day_file(NOON)).unwrap(), LINE);
}
