//! What can be asked of the notification service.
//!
//! An action's key is notification text, so the `Debug` of an invocation prints its length only.
use super::notifications::DoNotDisturb;
use serde::{Deserialize, Serialize};
use std::fmt;

/// The key of the action a click on a notification runs.
pub const DEFAULT_ACTION: &str = "default";

/// A compositor's one-time permission for an app to raise its own window, sent with an action.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivationToken(String);

impl ActivationToken {
    /// The token the compositor answered with.
    #[must_use]
    pub const fn new(token: String) -> Self {
        Self(token)
    }

    /// What the app hands back to the compositor.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ActivationToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ActivationToken")
            .finish_non_exhaustive()
    }
}

/// Which action of which entry to run.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invocation {
    id: u32,
    key: String,
    token: Option<ActivationToken>,
}

impl Invocation {
    /// The action the app of the entry `id` knows as `key`.
    #[must_use]
    pub const fn new(id: u32, key: String) -> Self {
        Self {
            id,
            key,
            token: None,
        }
    }

    /// This invocation, with `token` for the app to raise its window with.
    #[must_use]
    pub fn with_token(mut self, token: ActivationToken) -> Self {
        self.token = Some(token);
        self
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

    /// The token the app is told ahead of the action, when there is one.
    #[must_use]
    pub const fn token(&self) -> Option<&ActivationToken> {
        self.token.as_ref()
    }
}

impl fmt::Debug for Invocation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Invocation")
            .field("id", &self.id)
            .field("key_bytes", &self.key.len())
            .field("token", &self.token)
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

impl NotificationRequest {
    /// Whether this request must not overtake an invocation made before it, which waits for its
    /// activation token: it runs an action, or removes what one could be run on.
    #[must_use]
    pub const fn keeps_order_with_invocations(&self) -> bool {
        matches!(self, Self::Invoke(_) | Self::Dismiss(_) | Self::Clear)
    }
}
