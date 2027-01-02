//! `cranky store`: list the files of saved data and clear them, and what the two print.

use super::inspect::{Format, table};
use super::{Command, format_of, group, internal_error, json_command, unknown_subcommand};
use clap::{Arg, ArgAction, ArgMatches, Command as ClapCommand};
use cranky_control::domain::{ClearReport, ClearTarget};
use cranky_store::domain::{FileState, OwnerName, SavedFile};
use serde_json::json;

pub(super) const STORE: &str = "store";
const LIST: &str = "list";
const CLEAR: &str = "clear";
const OWNER: &str = "owner";
const ALL: &str = "all";

/// What a `store` line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) enum StoreCommand {
    List(Format),
    Clear(ClearTarget),
}

/// `store`: the commands on the data modules and services save.
pub(super) fn store_group() -> ClapCommand {
    let list = json_command(
        LIST,
        "Lists the files of saved data. A running bar writes a change up to 5 seconds later, \
         so the list can be that far behind it",
    );
    group(
        STORE,
        "The data modules and services keep across restarts",
        [list, clear_command()],
    )
}

/// `store clear <owner>...|--all`.
fn clear_command() -> ClapCommand {
    let owners = Arg::new(OWNER)
        .value_name("OWNER")
        .num_args(1..)
        .value_parser(parse_owner)
        .conflicts_with(ALL)
        .required_unless_present(ALL)
        .help("A module's script name, or cranky.notifications");
    let all = Arg::new(ALL)
        .long(ALL)
        .action(ArgAction::SetTrue)
        .help("Clear every owner with something saved");
    ClapCommand::new(CLEAR)
        .about("Deletes saved data; a running bar reloads the modules it belonged to")
        .arg(owners)
        .arg(all)
}

/// Checks an owner name, which makes a bad one a usage error before anything is deleted.
fn parse_owner(name: &str) -> Result<String, String> {
    OwnerName::parse(name)
        .map(|owner| owner.as_str().to_owned())
        .map_err(|error| error.to_string())
}

/// The command a `store` line names.
pub(super) fn parse_store(matches: &ArgMatches) -> Result<Command, clap::Error> {
    let (verb, leaf) = matches
        .subcommand()
        .ok_or_else(|| unknown_subcommand(STORE))?;
    match verb {
        LIST => Ok(Command::Store(StoreCommand::List(format_of(leaf)))),
        CLEAR => Ok(Command::Store(StoreCommand::Clear(target_of(leaf)?))),
        _ => Err(unknown_subcommand(&format!("{STORE} {verb}"))),
    }
}

/// Whose data a `store clear` line names.
fn target_of(leaf: &ArgMatches) -> Result<ClearTarget, clap::Error> {
    if leaf.get_flag(ALL) {
        return Ok(ClearTarget::All);
    }
    let names = leaf.try_get_many::<String>(OWNER).map_err(internal_error)?;
    Ok(ClearTarget::Named(
        names.into_iter().flatten().cloned().collect(),
    ))
}

/// What `store list` prints for `files`: nothing in the text form when there are none.
pub(in crate::app) fn render_files(files: &[SavedFile], format: Format) -> String {
    match format {
        Format::Json => {
            let files: Vec<_> = files.iter().map(json_of).collect();
            format!("{}\n", json!({ "files": files }))
        }
        Format::Text => text_of(files),
    }
}

fn json_of(file: &SavedFile) -> serde_json::Value {
    json!({
        "owner": file.owner().as_str(),
        "bytes": file.bytes(),
        "bad": file.state() == FileState::Bad,
    })
}

fn text_of(files: &[SavedFile]) -> String {
    if files.is_empty() {
        return String::new();
    }
    let header = ["OWNER", "BYTES", "STATE"].map(str::to_owned).to_vec();
    let rows: Vec<_> = std::iter::once(header)
        .chain(files.iter().map(row_of))
        .collect();
    table(&rows)
}

fn row_of(file: &SavedFile) -> Vec<String> {
    let state = match file.state() {
        FileState::Saved => "saved",
        FileState::Bad => "bad, kept aside",
    };
    vec![
        file.owner().as_str().to_owned(),
        file.bytes().to_string(),
        state.to_owned(),
    ]
}

/// What `store clear` prints: each cleared owner on a line of its own.
pub(in crate::app) fn render_cleared(report: &ClearReport) -> String {
    report
        .cleared()
        .iter()
        .flat_map(|owner| [owner.as_str(), "\n"])
        .collect()
}

#[cfg(test)]
mod tests;
