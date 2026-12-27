//! The toasts of the notification service.

use super::NOW;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::notifications::{
    NotificationItem, NotificationsState, Service, Toast, Urgency,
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
