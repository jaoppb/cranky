//! The closing of notifications, which their senders are told of.

/// Why a notification left the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    /// Its time ran out, or the list had to make room for another.
    Expired,
    /// A person dismissed it, cleared the list or acted on it.
    Dismissed,
    /// An app asked for it to be closed.
    Closed,
}

impl CloseReason {
    /// The number the notification specification gives the reason.
    #[must_use]
    pub const fn number(self) -> u32 {
        match self {
            Self::Expired => 1,
            Self::Dismissed => 2,
            Self::Closed => 3,
        }
    }
}

/// One notification that left the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Close {
    id: u32,
    reason: CloseReason,
}

impl Close {
    /// The closing of the notification `id` for `reason`.
    pub(super) const fn new(id: u32, reason: CloseReason) -> Self {
        Self { id, reason }
    }

    /// The number of the notification.
    #[must_use]
    pub const fn id(self) -> u32 {
        self.id
    }

    /// Why it was closed.
    #[must_use]
    pub const fn reason(self) -> CloseReason {
        self.reason
    }
}
