//! `cranky bar hide|show|toggle`: the commands that map and unmap named bars on the running bar.

use super::{NAME, group};
use clap::error::ErrorKind;
use clap::{Arg, ArgAction, ArgMatches, Command as ClapCommand};
use cranky_control::domain::{BarSelector, BarVerb, ControlCommand};

pub(super) const BAR: &str = "bar";
const MONITOR: &str = "monitor";

/// `bar`: hide, show and toggle named bars on the running bar.
pub(super) fn bar_group() -> ClapCommand {
    group(
        BAR,
        "Hides, shows and toggles the bars of the running bar",
        [
            verb_command(BarVerb::Hide, "Hides the bars"),
            verb_command(BarVerb::Show, "Shows the bars"),
            verb_command(
                BarVerb::Toggle,
                "Hides the bars if any is shown, otherwise shows them all",
            ),
        ],
    )
}

/// The command of `verb`: the bar names and the repeatable `--monitor`.
fn verb_command(verb: BarVerb, about: &'static str) -> ClapCommand {
    ClapCommand::new(verb.as_str())
        .about(about)
        .arg(
            Arg::new(NAME)
                .value_name("NAME")
                .num_args(1..)
                .help("The bars to target; default: the bars configured to be shown"),
        )
        .arg(
            Arg::new(MONITOR)
                .long(MONITOR)
                .value_name("OUTPUT")
                .action(ArgAction::Append)
                .help("An output to act on, repeatable; default: every output"),
        )
}

/// The control command a `bar` verb names, or `None` when `verb` is not one of the three.
pub(super) fn bar_command(
    verb: &str,
    leaf: &ArgMatches,
) -> Option<Result<ControlCommand, clap::Error>> {
    let verb = [BarVerb::Hide, BarVerb::Show, BarVerb::Toggle]
        .into_iter()
        .find(|candidate| candidate.as_str() == verb)?;
    Some(selector_of(leaf).map(|selector| ControlCommand::Bar(verb, selector)))
}

/// The bars and outputs `leaf` lists.
fn selector_of(leaf: &ArgMatches) -> Result<BarSelector, clap::Error> {
    let values = |id: &str| -> Result<Vec<String>, clap::Error> {
        let given = leaf
            .try_get_many::<String>(id)
            .map_err(|error| clap::Error::raw(ErrorKind::Io, error))?;
        Ok(given.map_or_else(Vec::new, |values| values.cloned().collect()))
    };
    Ok(BarSelector::new(values(NAME)?, values(MONITOR)?))
}
