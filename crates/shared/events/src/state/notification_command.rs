//! What a person asks of the notification service and waits to hear back about, as the command
//! line does; a module's [`NotificationRequest`](super::notifications::NotificationRequest) is
//! not answered.
use super::notifications::{DoNotDisturb, NotificationsState};
use tokio::sync::oneshot;

/// One thing asked of the service that it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationCommand {
    /// Turn do not disturb on or off.
    SetDnd(DoNotDisturb),
    /// Turn do not disturb on when it is off, and off when it is on.
    ToggleDnd,
    /// Say whether do not disturb is on.
    DndStatus,
    /// Remove the entry with this id, or the newest one when there is none: the newest showing
    /// as a toast, else the newest of the list.
    Dismiss(Option<u32>),
    /// Remove every entry.
    Clear,
    /// Give the list.
    List,
}

/// Why nothing is received, as far as the service can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Absence {
    /// Another daemon has the name, described as the log describes it.
    HeldBy(String),
    /// There is no session bus, or it has not given the name yet.
    NoName,
}

/// What the service answers a [`NotificationCommand`] with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationAnswer {
    /// It was done, or there was nothing to do.
    Done,
    /// Do not disturb as it now is.
    Dnd(DoNotDisturb),
    /// The list as it is now; its `Debug` prints no notification text.
    List(NotificationsState),
    /// No open entry has this id.
    Unknown(u32),
    /// Notifications are not being received, so nothing was done.
    Unavailable(Absence),
}

/// A command on its way to the service, with where the service answers it.
#[derive(Debug)]
pub struct NotificationOrder {
    command: NotificationCommand,
    answer: oneshot::Sender<NotificationAnswer>,
}

impl NotificationOrder {
    /// An order for `command`, answered through `answer`.
    #[must_use]
    pub const fn new(
        command: NotificationCommand,
        answer: oneshot::Sender<NotificationAnswer>,
    ) -> Self {
        Self { command, answer }
    }

    /// Splits the order into the command and the sender of its answer.
    #[must_use]
    pub fn into_parts(self) -> (NotificationCommand, oneshot::Sender<NotificationAnswer>) {
        (self.command, self.answer)
    }
}
