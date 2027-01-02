//! `cranky notifications`: do not disturb, dismiss, clear and list, asked of the notification
//! service of the running bar over its control socket, and what they print.

use super::inspect::{Format, table};
use super::{Command, format_of, group, internal_error, json_command, unknown_subcommand};
use clap::builder::RangedU64ValueParser;
use clap::{Arg, ArgMatches, Command as ClapCommand};
use cranky_control::instances::Answer;
use cranky_events::state::notification_command::{ActionOrder, ActionTarget, NotificationCommand};
use cranky_events::state::notifications::{
    DoNotDisturb, Invocation, NotificationItem, NotificationsState, Urgency,
};
use serde_json::json;

pub(super) const NOTIFICATIONS: &str = "notifications";
const DND: &str = "dnd";
const DISMISS: &str = "dismiss";
const CLEAR: &str = "clear";
const LIST: &str = "list";
const INVOKE: &str = "invoke";
const ACTION_KEY: &str = "key";
const NOTIFICATION_ID: &str = "id";

/// The verbs of `dnd`, what each asks and what it says in `--help`.
const DND_VERBS: [(&str, NotificationCommand, &str); 4] = [
    (
        "on",
        NotificationCommand::SetDnd(DoNotDisturb::Active),
        "Turns do not disturb on and prints `on`",
    ),
    (
        "off",
        NotificationCommand::SetDnd(DoNotDisturb::Inactive),
        "Turns do not disturb off and prints `off`",
    ),
    (
        "toggle",
        NotificationCommand::ToggleDnd,
        "Flips do not disturb and prints what it now is",
    ),
    (
        "status",
        NotificationCommand::DndStatus,
        "Prints whether do not disturb is `on` or `off`",
    ),
];

/// `notifications`: the commands answered by the notification service.
pub(super) fn notifications_group() -> ClapCommand {
    let dismiss = ClapCommand::new(DISMISS)
        .about("Dismisses a notification; with no id, the newest toast, else the newest entry")
        .arg(id_arg());
    group(
        NOTIFICATIONS,
        "Controls the notifications of the running bar",
        [
            dnd_group(),
            dismiss,
            invoke_command(),
            ClapCommand::new(CLEAR).about("Dismisses every notification"),
            json_command(LIST, "Lists the notifications, newest first"),
        ],
    )
}

fn id_arg() -> Arg {
    Arg::new(NOTIFICATION_ID)
        .value_name("ID")
        .value_parser(RangedU64ValueParser::<u32>::new())
        .help("The id `notifications list` shows")
}

fn invoke_command() -> ClapCommand {
    let key = Arg::new(ACTION_KEY).value_name("KEY").help(
        "The key of the action, as `notifications list --json` shows it; without one, `default`",
    );
    ClapCommand::new(INVOKE)
        .about("Runs an action of a notification; with no id, the default one of the newest")
        .arg(id_arg())
        .arg(key)
}

fn dnd_group() -> ClapCommand {
    group(
        DND,
        "Do not disturb, which holds toasts back",
        DND_VERBS.map(|(verb, _command, about)| ClapCommand::new(verb).about(about)),
    )
}

/// The command a `notifications` line names.
pub(super) fn parse_notifications(matches: &ArgMatches) -> Result<Command, clap::Error> {
    let (verb, leaf) = matches
        .subcommand()
        .ok_or_else(|| unknown_subcommand(NOTIFICATIONS))?;
    let command = match verb {
        DND => dnd_of(leaf)?,
        DISMISS => NotificationCommand::Dismiss(id_of(leaf)?),
        CLEAR => NotificationCommand::Clear,
        INVOKE => invoke_of(leaf)?,
        LIST => {
            return Ok(Command::Notifications(
                NotificationCommand::List,
                format_of(leaf),
            ));
        }
        _ => return Err(unknown_subcommand(verb)),
    };
    Ok(Command::Notifications(command, Format::Text))
}

fn dnd_of(matches: &ArgMatches) -> Result<NotificationCommand, clap::Error> {
    let (verb, _leaf) = matches
        .subcommand()
        .ok_or_else(|| unknown_subcommand(DND))?;
    DND_VERBS
        .iter()
        .find(|(name, ..)| *name == verb)
        .map(|(_name, command, _about)| command.clone())
        .ok_or_else(|| unknown_subcommand(verb))
}

fn invoke_of(leaf: &ArgMatches) -> Result<NotificationCommand, clap::Error> {
    let key = leaf
        .try_get_one::<String>(ACTION_KEY)
        .map_err(internal_error)?;
    let target = match (id_of(leaf)?, key) {
        (None, _) => ActionTarget::Newest,
        (Some(id), None) => ActionTarget::Default(id),
        (Some(id), Some(key)) => ActionTarget::Named(Invocation::new(id, key.clone())),
    };
    Ok(NotificationCommand::Invoke(ActionOrder::new(target)))
}

fn id_of(leaf: &ArgMatches) -> Result<Option<u32>, clap::Error> {
    let id = leaf
        .try_get_one::<u32>(NOTIFICATION_ID)
        .map_err(internal_error)?;
    Ok(id.copied())
}

/// What `answer` prints: `on` or `off` for do not disturb, the list as `format` says, and
/// nothing for a command that was only done.
pub(in crate::app) fn render(answer: &Answer, format: Format) -> String {
    match answer {
        Answer::Dnd(DoNotDisturb::Active) => "on\n".to_owned(),
        Answer::Dnd(DoNotDisturb::Inactive) => "off\n".to_owned(),
        Answer::Notifications(state) => list(state, format),
        Answer::Done | Answer::Instances(_) | Answer::Stats(_) | Answer::Cleared(_) => {
            String::new()
        }
    }
}

/// The state as the JSON object scripts see, or a table `ID APP URGENCY SUMMARY`.
fn list(state: &NotificationsState, format: Format) -> String {
    match format {
        Format::Json => format!("{}\n", json!(state)),
        Format::Text => {
            let head = ["ID", "APP", "URGENCY", "SUMMARY"].map(str::to_owned);
            let rows: Vec<Vec<String>> = std::iter::once(head.to_vec())
                .chain(state.items().iter().map(cells))
                .collect();
            table(&rows)
        }
    }
}

/// The table cells of one entry; a repeated one says how often after its summary.
fn cells(item: &NotificationItem) -> Vec<String> {
    let urgency = match item.urgency() {
        Urgency::Low => "low",
        Urgency::Normal => "normal",
        Urgency::Critical => "critical",
    };
    let summary = match item.count() {
        0 | 1 => item.summary().to_owned(),
        count => format!("{} (x{count})", item.summary()),
    };
    vec![
        item.id().to_string(),
        item.app().to_owned(),
        urgency.to_owned(),
        summary,
    ]
}

#[cfg(test)]
mod tests;
