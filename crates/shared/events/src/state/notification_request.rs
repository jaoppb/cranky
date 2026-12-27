//! What can be asked of the notification service.
//!
//! An action's key is notification text, so the `Debug` of an invocation prints its length only.
use super::notifications::DoNotDisturb;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The key of the action a click on a notification runs.
pub const DEFAULT_ACTION: &str = "default";

/// Which action of which entry to run.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invocation {
    id: u32,
    key: String,
}

impl Invocation {
    /// The action the app of the entry `id` knows as `key`.
    #[must_use]
    pub const fn new(id: u32, key: String) -> Self {
        Self { id, key }
    }

    /// The number of the entry.
    #[must_use]
    pub const fn id(&self) -> u32 {
        self.id
    }

    /// The app's name for the action.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }
}

impl fmt::Debug for Invocation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Invocation")
            .field("id", &self.id)
            .field("key_bytes", &self.key.len())
            .finish_non_exhaustive()
    }
}

/// What can be asked of the notification service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotificationRequest {
    /// Remove the entry with this id.
    Dismiss(u32),
    /// Remove every entry.
    Clear,
    /// Turn do not disturb on or off.
    SetDnd(DoNotDisturb),
    /// Turn do not disturb on when it is off, and off when it is on.
    ToggleDnd,
    /// Count every entry as seen.
    MarkRead,
    /// Run an action of an entry.
    Invoke(Invocation),
}
