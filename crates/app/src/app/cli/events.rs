//! `cranky events [--topic <topic>]…`: streams the events of the running bar until interrupted.

use super::{Command, EVENTS, internal_error};
use clap::{Arg, ArgAction, ArgMatches, Command as ClapCommand};

const TOPIC: &str = "topic";

/// The topic `cranky events` listens to when none is given.
const DEFAULT_TOPIC: &str = "surface";

/// `events`: subscribes to the running bar and prints each event as it happens.
pub(super) fn events_command() -> ClapCommand {
    ClapCommand::new(EVENTS)
        .about("Prints the events of the running bar, one JSON line each, until interrupted")
        .long_about(
            "Prints the events of the running bar, one JSON line each, until interrupted.\n\n\
             The `surface` topic sends `surface.visibility` when a surface is shown or hidden; the \
             deprecated `bar` topic sends the same as `bar.visibility`. Only changes are sent, not \
             the current state. The command exits 1 when the bar goes away.",
        )
        .arg(
            Arg::new(TOPIC)
                .long(TOPIC)
                .value_name("TOPIC")
                .action(ArgAction::Append)
                .default_value(DEFAULT_TOPIC)
                .help("A topic to listen to, repeatable"),
        )
}

/// The command `events` names, listening to the topics `leaf` lists.
pub(super) fn parse_events(leaf: &ArgMatches) -> Result<Command, clap::Error> {
    let topics = leaf
        .try_get_many::<String>(TOPIC)
        .map_err(internal_error)?
        .map_or_else(Vec::new, |topics| topics.cloned().collect());
    Ok(Command::Events(topics))
}
