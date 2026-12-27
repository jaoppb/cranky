//! The clap definition of `config migrate` and how its matches become a [`Migrate`].

use super::Migrate;
use crate::app::cli::eject::Overwrite;
use clap::{Arg, ArgAction, ArgMatches, Command as ClapCommand};

const MIGRATE: &str = "migrate";
const WRITE: &str = "write";
const FORCE: &str = "force";

/// The name of the command inside the `config` group.
pub(in crate::app::cli) const NAME: &str = MIGRATE;

/// `config migrate [--write [--force]]`.
pub(in crate::app::cli) fn migrate_command() -> ClapCommand {
    ClapCommand::new(MIGRATE)
        .about("Rewrites the old keys of the config: [bar.*] and [root] as [surface.*]")
        .long_about(
            "Rewrites the [bar.<name>] tables of the config, and the removed [root], as \
             [surface.<name>], click_other_bar as click_other_surface, the drawer_toggle option \
             `bar` as `surface` and the popup's removed `embed` key as `paint`, keeping comments \
             and the order of its keys, and prints the result. It refuses a result that would not \
             behave as the file does. With --write the config is saved as <config>.bak and then \
             replaced; the backup is the way back to an older cranky. A symlinked config is \
             followed and its target rewritten.",
        )
        .arg(
            Arg::new(WRITE)
                .long(WRITE)
                .action(ArgAction::SetTrue)
                .help("Save a backup and rewrite the config file instead of printing"),
        )
        .arg(
            Arg::new(FORCE)
                .long(FORCE)
                .action(ArgAction::SetTrue)
                .requires(WRITE)
                .help("With --write, replace a backup that already exists"),
        )
}

/// The migration `leaf` names.
pub(in crate::app::cli) fn parse_migrate(leaf: &ArgMatches) -> Migrate {
    if !leaf.get_flag(WRITE) {
        return Migrate::Print;
    }
    Migrate::Write(if leaf.get_flag(FORCE) {
        Overwrite::Allow
    } else {
        Overwrite::Refuse
    })
}
