//! The `[notifications]` table of `config.toml`: whether Cranky receives notifications, and how
//! long one shows when its app leaves that to the server.
use std::fmt;

use serde::{Deserialize, Serialize};

/// The lowest `timeout_ms` the table accepts.
const MIN_TIMEOUT_MS: u64 = 1000;
/// The highest `timeout_ms` the table accepts.
const MAX_TIMEOUT_MS: u64 = 60_000;
/// The `timeout_ms` used when the table does not set one.
const DEFAULT_TIMEOUT_MS: u64 = 5000;

/// Whether Cranky claims the notification service of the session.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(from = "bool", into = "bool")]
pub enum Reception {
    /// Notifications are left to another daemon.
    #[default]
    Disabled,
    /// Cranky receives notifications.
    Enabled,
}

impl From<bool> for Reception {
    fn from(enabled: bool) -> Self {
        if enabled {
            Self::Enabled
        } else {
            Self::Disabled
        }
    }
}

impl From<Reception> for bool {
    fn from(reception: Reception) -> Self {
        reception == Reception::Enabled
    }
}

/// How many milliseconds a notification shows when its app sets no time, from 1000 to 60000.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "serde_json::Number", into = "u64")]
pub struct ToastTimeout(u64);

impl ToastTimeout {
    /// The time in milliseconds.
    #[must_use]
    pub const fn millis(self) -> u64 {
        self.0
    }
}

impl Default for ToastTimeout {
    fn default() -> Self {
        Self(DEFAULT_TIMEOUT_MS)
    }
}

impl From<ToastTimeout> for u64 {
    fn from(timeout: ToastTimeout) -> Self {
        timeout.0
    }
}

/// The `timeout_ms` of `[notifications]` is not a whole number inside its bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastTimeoutOutOfRange(serde_json::Number);

impl fmt::Display for ToastTimeoutOutOfRange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "notifications.timeout_ms is {}, it must be from {MIN_TIMEOUT_MS} to {MAX_TIMEOUT_MS}",
            self.0
        )
    }
}

impl std::error::Error for ToastTimeoutOutOfRange {}

impl TryFrom<serde_json::Number> for ToastTimeout {
    type Error = ToastTimeoutOutOfRange;

    fn try_from(number: serde_json::Number) -> Result<Self, Self::Error> {
        number
            .as_u64()
            .filter(|millis| (MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(millis))
            .map(Self)
            .ok_or(ToastTimeoutOutOfRange(number))
    }
}

/// The `[notifications]` table: `enabled` makes Cranky receive notifications (off by default) and
/// `timeout_ms` sets how long one shows when its app sets no time (5000 by default, from 1000 to
/// 60000).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct NotificationsConfig {
    #[serde(default)]
    enabled: Reception,
    #[serde(default)]
    timeout_ms: ToastTimeout,
}

impl NotificationsConfig {
    /// Whether Cranky receives notifications.
    #[must_use]
    pub const fn enabled(&self) -> Reception {
        self.enabled
    }

    /// How long a notification shows when its app sets no time.
    #[must_use]
    pub const fn timeout_ms(&self) -> ToastTimeout {
        self.timeout_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(content: &str) -> Result<NotificationsConfig, toml::de::Error> {
        toml::from_str(content)
    }

    #[test]
    fn an_empty_table_is_off_with_five_seconds() {
        let notifications = parse("").unwrap();
        assert_eq!(notifications.enabled(), Reception::Disabled);
        assert_eq!(notifications.timeout_ms().millis(), 5000);
        assert_eq!(notifications, NotificationsConfig::default());
        assert_eq!(parse("enabled = false").unwrap(), notifications);
    }

    #[test]
    fn enabled_and_timeout_are_read() {
        let notifications = parse("enabled = true\ntimeout_ms = 8000").unwrap();
        assert_eq!(notifications.enabled(), Reception::Enabled);
        assert_eq!(notifications.timeout_ms().millis(), 8000);
    }

    #[test]
    fn the_bounds_are_inclusive() {
        for millis in [1000, 60_000] {
            let notifications = parse(&format!("timeout_ms = {millis}")).unwrap();
            assert_eq!(notifications.timeout_ms().millis(), millis);
        }
    }

    #[test]
    fn a_timeout_out_of_bounds_names_the_key_and_the_bounds() {
        for value in ["0", "999", "60001", "-5", "1500.5"] {
            let error = parse(&format!("timeout_ms = {value}"))
                .unwrap_err()
                .to_string();
            assert!(error.contains("notifications.timeout_ms"), "{error}");
            assert!(error.contains("1000 to 60000"), "{error}");
        }
    }
}
