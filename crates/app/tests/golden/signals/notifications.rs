//! The toasts of the notification service.

use super::NOW;

/// The sources of the pictures the golden store holds: a square one, a wide one and an app's
/// icon.
pub(crate) const FACE: &str = "notification:face";
pub(crate) const WIDE: &str = "notification:wide";
pub(crate) const APP: &str = "notification:app";
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::notifications::{
    DoNotDisturb, NotificationAction, NotificationItem, NotificationsState, Service, Toast, Urgency,
};

/// A toast `id` from `app` saying `summary` and `body`, that arrived a minute per `id` ago.
fn item(id: u32, (app, summary, body): (&str, &str, &str)) -> NotificationItem {
    let text = (app.to_string(), summary.to_string(), body.to_string());
    let age = i64::from(id).saturating_mul(60);
    NotificationItem::new(id, text, NOW.saturating_sub(age)).with_toast(Toast::Shown)
}

fn publish(hub: &SignalHub, items: Vec<NotificationItem>) -> Vec<SignalKind> {
    let state = NotificationsState::new(Service::Available, items);
    hub.notifications_tx().send_replace(state);
    vec![SignalKind::Notifications]
}

fn progress() -> NotificationItem {
    item(1, ("backup", "Copying files", "40 of 100 GB"))
        .with_value(40)
        .with_count(3)
}

fn playing() -> NotificationItem {
    item(2, ("music", "Now playing", "A song by somebody")).with_urgency(Urgency::Low)
}

/// `item` offering `actions`, each a key and its label.
fn offering(item: NotificationItem, actions: &[(&str, &str)]) -> NotificationItem {
    let actions = actions
        .iter()
        .map(|(key, label)| NotificationAction::new((*key).to_string(), (*label).to_string()))
        .collect();
    item.with_actions(actions)
}

/// Two buttons beside a default action, five actions with long labels, and a critical one.
pub(crate) fn with_actions(hub: &SignalHub) -> Vec<SignalKind> {
    let chat = offering(
        item(1, ("chat", "Ana: are we still on?", "see you there")),
        &[
            ("default", "Open"),
            ("reply", "Reply"),
            ("read", "Mark as read"),
        ],
    );
    let mail = offering(
        item(2, ("mail", "3 new messages", "")),
        &[
            ("default", "Open"),
            ("read", "Mark as read"),
            ("all", "Reply to everyone"),
            ("archive", "Move to archive"),
            ("mute", "Mute"),
            ("spam", "Spam"),
        ],
    );
    let power = item(3, ("power", "Battery at 5%", "plug in now.")).with_urgency(Urgency::Critical);
    let power = offering(power, &[("suspend", "Suspend"), ("hibernate", "Hibernate")]);
    publish(hub, vec![chat, mail, power])
}

/// `item` showing the pictures `image` and `icon`, each a source the golden store holds.
fn pictured(item: NotificationItem, (image, icon): (&str, &str)) -> NotificationItem {
    let item = match image {
        "" => item,
        image => item.with_image(image.to_string()),
    };
    match icon {
        "" => item,
        icon => item.with_icon(icon.to_string()),
    }
}

/// A critical one with both pictures, a long one with both, one with the app's icon alone, a
/// wide picture alone over a progress, and a low one with both.
pub(crate) fn with_pictures(hub: &SignalHub) -> Vec<SignalKind> {
    let power = item(1, ("power", "Battery at 5%", "plug in now.")).with_urgency(Urgency::Critical);
    let power = offering(power, &[("suspend", "Suspend"), ("hibernate", "Hibernate")]);
    let chat = item(
        2,
        (
            "chat",
            "Ana: are we still on for tonight? I can book the table if you say so",
            "the place on the corner closes at ten, so we should be there by eight. tell me \
             how many are coming and I will sort the rest of it out.",
        ),
    );
    let chat = offering(chat, &[("reply", "Reply"), ("read", "Mark as read")]);
    let mail = item(3, ("mail", "3 new messages", ""));
    let shot = item(4, ("screenshot", "Screenshot saved", "")).with_value(40);
    let items = vec![
        pictured(power, (FACE, APP)),
        pictured(chat, (FACE, APP)),
        pictured(mail, ("", APP)),
        pictured(shot, (WIDE, "")),
        pictured(playing(), (FACE, APP)),
    ];
    publish(hub, items)
}

/// One with a title and a body.
pub(crate) fn one_listed(hub: &SignalHub) -> Vec<SignalKind> {
    let chat = item(1, ("chat", "A new message", "see you there"));
    let actions = [("reply", "Reply"), ("read", "Mark as read")];
    publish(hub, vec![offering(chat, &actions)])
}

/// A progress with a count, a low one and one with a title alone.
pub(crate) fn toasts(hub: &SignalHub) -> Vec<SignalKind> {
    let title_only = item(3, ("mail", "3 new messages", ""));
    publish(hub, vec![progress(), playing(), title_only])
}

/// A critical one under a normal one, which it goes above.
pub(crate) fn critical(hub: &SignalHub) -> Vec<SignalKind> {
    let power = item(4, ("power", "Battery at 5%", "plug in now.")).with_urgency(Urgency::Critical);
    publish(hub, vec![progress(), power])
}

/// Eight, three more than the stack holds.
pub(crate) fn burst(hub: &SignalHub) -> Vec<SignalKind> {
    let items = (1..=8)
        .map(|id| item(id, ("chat", "A new message", "see you there")))
        .collect();
    publish(hub, items)
}

/// A long app name, title and body, with line breaks and a word too long for a line.
pub(crate) fn long_text(hub: &SignalHub) -> Vec<SignalKind> {
    let body = "the place on the corner closes at ten, so we should be there by eight.\n\
                tell me how many are coming and I will sort the rest of it out\n\
                before the end of the afternoon, with the table by the window.";
    let chat = item(
        1,
        (
            "a messaging application with a very long name",
            "Ana: are we still on for tonight? I can book the table if you say so",
            body,
        ),
    );
    let link = item(
        2,
        (
            "browser",
            "Download",
            "https://example.org/a/very/long/path/to/a/file.tar.gz",
        ),
    );
    publish(hub, vec![chat, link])
}

/// Publishes `state`, read by a module that takes the time of the case.
fn publish_state(hub: &SignalHub, state: NotificationsState) -> Vec<SignalKind> {
    hub.notifications_tx().send_replace(state);
    vec![SignalKind::Notifications]
}

const fn counted(unread: u32, urgent: u32, dnd: DoNotDisturb) -> NotificationsState {
    NotificationsState::new(Service::Available, Vec::new())
        .with_unread(unread)
        .with_urgent(urgent)
        .with_dnd(dnd)
}

/// Three not seen yet, none critical.
pub(crate) fn unread(hub: &SignalHub) -> Vec<SignalKind> {
    publish_state(hub, counted(3, 0, DoNotDisturb::Inactive))
}

/// Everything seen.
pub(crate) fn all_read(hub: &SignalHub) -> Vec<SignalKind> {
    publish_state(hub, counted(0, 0, DoNotDisturb::Inactive))
}

/// Three not seen yet, one of them critical.
pub(crate) fn urgent(hub: &SignalHub) -> Vec<SignalKind> {
    publish_state(hub, counted(3, 1, DoNotDisturb::Inactive))
}

/// Do not disturb on, three not seen yet.
pub(crate) fn quiet(hub: &SignalHub) -> Vec<SignalKind> {
    publish_state(hub, counted(3, 0, DoNotDisturb::Active))
}

/// The list of a service that receives and has nothing.
pub(crate) fn nothing_listed(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, Vec::new())
}

/// A critical one, a progress with a count and a low one.
pub(crate) fn listed(hub: &SignalHub) -> Vec<SignalKind> {
    let power = item(1, ("power", "Battery at 5%", "plug in now.")).with_urgency(Urgency::Critical);
    publish(hub, vec![power, progress(), playing()])
}

/// One under do not disturb.
pub(crate) fn listed_quietly(hub: &SignalHub) -> Vec<SignalKind> {
    let items = vec![item(3, ("mail", "3 new messages", ""))];
    let state = NotificationsState::new(Service::Available, items).with_dnd(DoNotDisturb::Active);
    publish_state(hub, state)
}

/// An entry that arrived `age` seconds before the time of the case.
fn aged(id: u32, age: i64) -> NotificationItem {
    let text = ("mail".to_string(), format!("Message {id}"), String::new());
    NotificationItem::new(id, text, NOW.saturating_sub(age)).with_toast(Toast::Shown)
}

/// One from today, one from yesterday and one older.
pub(crate) fn days_apart(hub: &SignalHub) -> Vec<SignalKind> {
    publish(
        hub,
        vec![aged(1, 120), aged(2, 40_000), aged(3, 3 * 86_400)],
    )
}
