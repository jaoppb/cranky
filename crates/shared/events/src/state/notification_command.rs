//! What a person asks of the notification service and waits to hear back about, as the command
//! line does; a module's [`NotificationRequest`](super::notifications::NotificationRequest) is
//! not answered.
use super::notifications::{
    ActivationToken, DEFAULT_ACTION, DoNotDisturb, Invocation, NotificationsState,
};
use tokio::sync::oneshot;

/// One thing asked of the service that it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// Run an action of an entry.
    Invoke(ActionOrder),
}

/// Which action the command line runs.
///
/// A key comes only with the number of its entry, and its `Debug` prints neither the key nor a
/// token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionTarget {
    /// The default action of the entry a dismissal with no number takes.
    Newest,
    /// The default action of this entry.
    Default(u32),
    /// The action this invocation names.
    Named(Invocation),
}

/// An action to run, with the token its app may raise its window with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionOrder {
    target: ActionTarget,
    token: Option<ActivationToken>,
}

impl ActionOrder {
    /// An order to run what `target` names, with no token yet.
    #[must_use]
    pub const fn new(target: ActionTarget) -> Self {
        Self {
            target,
            token: None,
        }
    }

    /// This order, with `token` for the app to raise its window with.
    #[must_use]
    pub fn with_token(mut self, token: ActivationToken) -> Self {
        self.token = Some(token);
        self
    }

    /// The number of the entry, `None` for the newest one.
    #[must_use]
    pub const fn id(&self) -> Option<u32> {
        match &self.target {
            ActionTarget::Newest => None,
            ActionTarget::Default(id) => Some(*id),
            ActionTarget::Named(invocation) => Some(invocation.id()),
        }
    }

    /// The key that was given, `None` when the default action was asked for.
    #[must_use]
    pub fn key(&self) -> Option<&str> {
        match &self.target {
            ActionTarget::Newest | ActionTarget::Default(_) => None,
            ActionTarget::Named(invocation) => Some(invocation.key()),
        }
    }

    /// What runs the action on the entry `id`, the token included.
    #[must_use]
    pub fn invocation(self, id: u32) -> Invocation {
        let key = self.key().unwrap_or(DEFAULT_ACTION).to_owned();
        let invocation = Invocation::new(id, key);
        match self.token {
            Some(token) => invocation.with_token(token),
            None => invocation,
        }
    }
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
    /// The entry with this id has no action with the key that was given.
    NoAction(u32),
    /// The entry with this id has no default action, which was asked for.
    NoDefaultAction(u32),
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
