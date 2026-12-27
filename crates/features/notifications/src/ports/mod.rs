//! What the notification service needs from the session bus.
use std::fmt;

use async_trait::async_trait;
use cranky_events::state::notifications::Invocation;
use thiserror::Error;
use tokio::sync::oneshot;

use crate::domain::close::Close;
use crate::domain::incoming::Incoming;

/// Why the session bus cannot be used.
#[derive(Debug, Error)]
pub enum BusError {
    /// The connection could not be made, or ended.
    #[error("the connection to the session bus failed: {0}")]
    Connection(String),
}

/// A session bus that notification sessions can be opened on.
#[async_trait]
pub trait NotificationBus: Send + Sync {
    /// Connects, serves the notification object and then asks for the name, without waiting to
    /// own it: what becomes of the name is reported by [`NotificationSession::next`].
    ///
    /// # Errors
    ///
    /// Returns [`BusError`] when no session could be opened.
    async fn connect(&self) -> Result<Box<dyn NotificationSession>, BusError>;
}

/// One connection serving notifications; dropping it closes it.
#[async_trait]
pub trait NotificationSession: Send {
    /// Waits for what happens next. Cancel safe: an event is lost by no dropped call.
    ///
    /// # Errors
    ///
    /// Returns [`BusError`] when the connection ended.
    async fn next(&mut self) -> Result<BusEvent, BusError>;

    /// Tells the bus that a notification closed (`NotificationClosed`).
    ///
    /// # Errors
    ///
    /// Returns [`BusError`] when it could not be said.
    async fn closed(&mut self, close: Close) -> Result<(), BusError>;

    /// Tells the bus that the action of `invocation` ran (`ActionInvoked`), giving the app its
    /// token just before (`ActivationToken`) when it has one.
    ///
    /// # Errors
    ///
    /// Returns [`BusError`] when it could not be said.
    async fn invoked(&mut self, invocation: &Invocation) -> Result<(), BusError>;

    /// Gives the name up.
    ///
    /// # Errors
    ///
    /// Returns [`BusError`] when it could not be given up.
    async fn release(&mut self) -> Result<(), BusError>;
}

/// What happened on a session.
#[derive(Debug)]
pub enum BusEvent {
    /// An app sent a notification.
    Arrived(Arrival),
    /// An app asked for a notification to be closed.
    CloseAsked(CloseAsked),
    /// The name changed hands.
    Name(Ownership),
}

/// A notification an app sent, waiting to be told its number.
#[derive(Debug)]
pub struct Arrival {
    incoming: Box<Incoming>,
    answer: oneshot::Sender<u32>,
}

impl Arrival {
    /// The arrival of `incoming`, and where its number is answered.
    #[must_use]
    pub fn new(incoming: Incoming) -> (Self, oneshot::Receiver<u32>) {
        let (answer, answered) = oneshot::channel();
        let incoming = Box::new(incoming);
        (Self { incoming, answer }, answered)
    }

    /// The notification, and the way to answer with its number.
    #[must_use]
    pub fn into_parts(self) -> (Incoming, oneshot::Sender<u32>) {
        (*self.incoming, self.answer)
    }
}

/// Whether the notification an app asked to close was open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAnswer {
    /// It was open, and is closed now.
    Found,
    /// No open notification has the number.
    NotFound,
}

/// A request of an app to close a notification, waiting to be told whether it was open.
#[derive(Debug)]
pub struct CloseAsked {
    id: u32,
    answer: oneshot::Sender<CloseAnswer>,
}

impl CloseAsked {
    /// The request to close `id`, and where it is answered.
    #[must_use]
    pub fn new(id: u32) -> (Self, oneshot::Receiver<CloseAnswer>) {
        let (answer, answered) = oneshot::channel();
        (Self { id, answer }, answered)
    }

    /// The number to close, and the way to answer.
    #[must_use]
    pub fn into_parts(self) -> (u32, oneshot::Sender<CloseAnswer>) {
        (self.id, self.answer)
    }
}

/// Who has the notification name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ownership {
    /// Cranky has it.
    Ours,
    /// Another program has it.
    HeldBy(Owner),
}

/// Another program holding the name, written `:1.42 (pid 1234, dunst)`, without what is unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    unique_name: String,
    pid: Option<u32>,
    process: Option<String>,
}

impl Owner {
    /// The owner connected as `unique_name`, of the process `pid` named `process`.
    #[must_use]
    pub const fn new(unique_name: String, pid: Option<u32>, process: Option<String>) -> Self {
        Self {
            unique_name,
            pid,
            process,
        }
    }
}

impl fmt::Display for Owner {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.unique_name)?;
        match (self.pid, self.process.as_deref()) {
            (Some(pid), Some(process)) => write!(formatter, " (pid {pid}, {process})"),
            (Some(pid), None) => write!(formatter, " (pid {pid})"),
            (None, Some(process)) => write!(formatter, " ({process})"),
            (None, None) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_an_owner_is_written_without_what_is_unknown() {
        let owner = |pid, process: Option<&str>| {
            Owner::new(":1.42".to_owned(), pid, process.map(str::to_owned)).to_string()
        };
        assert_eq!(owner(Some(7), Some("dunst")), ":1.42 (pid 7, dunst)");
        assert_eq!(owner(Some(7), None), ":1.42 (pid 7)");
        assert_eq!(owner(None, Some("dunst")), ":1.42 (dunst)");
        assert_eq!(owner(None, None), ":1.42");
    }
}
