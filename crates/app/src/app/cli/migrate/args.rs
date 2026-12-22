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
        .about(
            "Rewrites the removed keys of the config: [root] as [bar.main], popup embed as paint",
        )
        .long_about(
            "Rewrites the removed [root] table of the config as [bar.main] and the popup's \
             removed `embed` key as `paint`, keeping its comments and the order of its keys, \
             and prints the result. With --write the config \
             is saved as <config>.bak and then replaced; the backup is the way back to a cranky \
             that predates [bar.*]. A symlinked config is followed and its target rewritten.",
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
