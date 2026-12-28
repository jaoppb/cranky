//! Why a command was refused: the codes of the wire and the error that carries one.
use std::fmt;

/// The stable, machine-readable reason of an error reply.
///
/// New codes do not change the protocol version: a client treats a code it does not know as a
/// plain failure and shows the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// The line was not valid JSON or did not match the request schema.
    BadRequest,
    /// The bar does not speak the requested protocol version.
    UnsupportedVersion,
    /// The bar does not recognise the command.
    UnknownCommand,
    /// The named module is not loaded.
    UnknownModule,
    /// The named style sheet is not used by any loaded module.
    UnknownStyle,
    /// The named bar is not configured.
    UnknownBar,
    /// The named output is not one the bar knows.
    UnknownMonitor,
    /// The system command queue is full, or the bar is shutting down.
    Busy,
    /// The answer does not fit in one reply line.
    ReplyTooLarge,
    /// Cranky is not receiving notifications.
    NotificationsUnavailable,
    /// No open notification has the id.
    UnknownNotification,
    /// The notification has no such action.
    UnknownAction,
}

impl ErrorCode {
    /// The code as it appears on the wire.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BadRequest => "bad_request",
            Self::UnsupportedVersion => "unsupported_version",
            Self::UnknownCommand => "unknown_command",
            Self::UnknownModule => "unknown_module",
            Self::UnknownStyle => "unknown_style",
            Self::UnknownBar => "unknown_bar",
            Self::UnknownMonitor => "unknown_monitor",
            Self::Busy => "busy",
            Self::ReplyTooLarge => "reply_too_large",
            Self::NotificationsUnavailable => "notifications_unavailable",
            Self::UnknownNotification => "unknown_notification",
            Self::UnknownAction => "unknown_action",
        }
    }
}

/// An error answer: a stable code and a message meant for people, which can change.
///
/// The code is kept as text, so a client can carry a code a newer bar sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorReply {
    code: String,
    message: String,
}

impl ErrorReply {
    /// An error with a code this version defines.
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::from_wire(code.as_str(), message)
    }

    /// An error as read off the wire, with any code.
    #[must_use]
    pub fn from_wire(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    /// The stable code.
    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The message for people.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ErrorReply {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for ErrorReply {}
