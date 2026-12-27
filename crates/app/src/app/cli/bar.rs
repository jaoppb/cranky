//! `cranky surface hide|show|toggle`, the commands that map and unmap named surfaces on the
//! running bar, and `cranky bar`, their deprecated spelling.

use super::{NAME, group};
use clap::error::ErrorKind;
use clap::{Arg, ArgAction, ArgMatches, Command as ClapCommand};
use cranky_control::domain::{BarSelector, BarVerb, ControlCommand};

pub(super) const SURFACE: &str = "surface";
pub(super) const BAR: &str = "bar";
const MONITOR: &str = "monitor";

/// The line `cranky bar` writes to stderr, newline included.
pub(in crate::app) const BAR_DEPRECATION: &str =
    "`cranky bar` is deprecated and stops working in v0.26.0: use `cranky surface`\n";

/// `surface`: hide, show and toggle named surfaces on the running bar.
pub(super) fn surface_group() -> ClapCommand {
    verbs(
        SURFACE,
        "Hides, shows and toggles the surfaces of the running bar",
    )
}

/// `bar`: the deprecated spelling of [`surface_group`].
pub(super) fn bar_group() -> ClapCommand {
    verbs(BAR, "Deprecated: use `surface`; stops working in v0.26.0")
}

/// The group `name` with the three verbs.
fn verbs(name: &'static str, about: &'static str) -> ClapCommand {
    group(
        name,
        about,
        [
            verb_command(BarVerb::Hide, "Hides the surfaces"),
            verb_command(BarVerb::Show, "Shows the surfaces"),
            verb_command(
                BarVerb::Toggle,
                "Hides the surfaces if any is shown, otherwise shows them all",
            ),
        ],
    )
}

/// The command of `verb`: the surface names and the repeatable `--monitor`.
fn verb_command(verb: BarVerb, about: &'static str) -> ClapCommand {
    ClapCommand::new(verb.as_str())
        .about(about)
        .arg(
            Arg::new(NAME)
                .value_name("NAME")
                .num_args(1..)
                .help("The surfaces to target; default: those configured to be shown"),
        )
        .arg(
            Arg::new(MONITOR)
                .long(MONITOR)
                .value_name("OUTPUT")
                .action(ArgAction::Append)
                .help("An output to act on, repeatable; default: every output"),
        )
}

/// The control command the `verb` of the group `noun` names, or `None` when `verb` is not one of
/// the three.
pub(super) fn surface_command(
    noun: &str,
    verb: &str,
    leaf: &ArgMatches,
) -> Option<Result<ControlCommand, clap::Error>> {
    let verb = [BarVerb::Hide, BarVerb::Show, BarVerb::Toggle]
        .into_iter()
        .find(|candidate| candidate.as_str() == verb)?;
    let command = if noun == BAR {
        ControlCommand::Bar
    } else {
        ControlCommand::Surface
    };
    Some(selector_of(leaf).map(|selector| command(verb, selector)))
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
