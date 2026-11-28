use std::fmt;

/// What the bar answers a command: `Ok` once it validated and queued the command, or the error.
pub type Reply = Result<(), ErrorReply>;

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
    /// The system command queue is full, or the bar is shutting down.
    Busy,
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
            Self::Busy => "busy",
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
