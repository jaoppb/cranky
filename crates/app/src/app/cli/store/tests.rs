use super::{StoreCommand, render_cleared, render_files};
use crate::app::cli::inspect::Format;
use crate::app::cli::{Cli, Command};
use cranky_control::domain::{ClearReport, ClearTarget};
use cranky_store::domain::{FileState, OwnerName, SavedFile};

fn file(owner: &str, state: FileState, bytes: u64) -> SavedFile {
    SavedFile::new(OwnerName::parse(owner).expect("owner"), state, bytes)
}

fn parse(args: &[&str]) -> Result<Command, clap::Error> {
    let line = std::iter::once("cranky").chain(args.iter().copied());
    Cli::try_parse_from(line).map(|cli| cli.command().clone())
}

fn store(args: &[&str]) -> StoreCommand {
    match parse(args).expect("a store line") {
        Command::Store(command) => command,
        other => panic!("not a store command: {other:?}"),
    }
}

#[test]
fn list_and_clear_are_read_from_the_line() {
    assert_eq!(store(&["store", "list"]), StoreCommand::List(Format::Text));
    assert_eq!(
        store(&["store", "list", "--json"]),
        StoreCommand::List(Format::Json)
    );
    assert_eq!(
        store(&["store", "clear", "clock", "cranky.notifications"]),
        StoreCommand::Clear(ClearTarget::Named(vec![
            "clock".to_owned(),
            "cranky.notifications".to_owned()
        ]))
    );
    assert_eq!(
        store(&["store", "clear", "--all"]),
        StoreCommand::Clear(ClearTarget::All)
    );
}

#[test]
fn clear_takes_names_or_all_and_refuses_a_name_that_is_no_owner() {
    for line in [
        &["store", "clear"][..],
        &["store", "clear", "clock", "--all"],
        &["store", "clear", "clock", "../secrets"],
        &["store"],
    ] {
        assert!(parse(line).is_err(), "{line:?}");
    }
}

#[test]
fn the_list_is_a_table_with_one_line_per_file() {
    let files = [
        file("clock", FileState::Saved, 42),
        file("clock", FileState::Bad, 7),
    ];

    let printed = render_files(&files, Format::Text);

    let lines: Vec<Vec<&str>> = printed
        .lines()
        .map(|line| line.split_whitespace().collect())
        .collect();
    assert_eq!(
        lines,
        [
            vec!["OWNER", "BYTES", "STATE"],
            vec!["clock", "42", "saved"],
            vec!["clock", "7", "bad,", "kept", "aside"],
        ]
    );
}

#[test]
fn no_files_print_nothing_as_text_and_an_empty_list_as_json() {
    assert_eq!(render_files(&[], Format::Text), "");
    assert_eq!(render_files(&[], Format::Json), "{\"files\":[]}\n");
}

#[test]
fn the_json_list_names_owner_bytes_and_whether_the_file_is_bad() {
    let files = [file("clock", FileState::Bad, 7)];

    let printed = render_files(&files, Format::Json);

    let value: serde_json::Value = serde_json::from_str(&printed).expect("json");
    assert_eq!(
        value,
        serde_json::json!({"files": [{"owner": "clock", "bytes": 7, "bad": true}]})
    );
    assert_eq!(printed.lines().count(), 1);
}

#[test]
fn cleared_owners_print_one_per_line() {
    let report = ClearReport::new(vec!["clock".to_owned(), "volume".to_owned()], Vec::new());

    assert_eq!(render_cleared(&report), "clock\nvolume\n");
    assert_eq!(render_cleared(&ClearReport::default()), "");
}
