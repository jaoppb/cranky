//! Sets a backlight through `org.freedesktop.login1`, which lets a user session do it without
//! root or a udev rule.
use async_trait::async_trait;
use tokio::sync::OnceCell;

use crate::ports::{BacklightWriter, BrightnessError};

/// The login manager's name on the system bus.
const LOGIN1: &str = "org.freedesktop.login1";
/// The session of the caller, whichever it is.
const SESSION_PATH: &str = "/org/freedesktop/login1/session/auto";
const SESSION_INTERFACE: &str = "org.freedesktop.login1.Session";

/// Calls `Session.SetBrightness` on the login manager.
#[derive(Debug)]
pub struct Login1Writer {
    connection: OnceCell<zbus::Connection>,
    destination: String,
}

impl Login1Writer {
    /// A writer that talks to the login manager on the system bus, connecting on first use.
    #[must_use]
    pub fn new() -> Self {
        Self::named(LOGIN1)
    }

    /// A writer that talks to whoever owns `destination`, as a test points it at a fake.
    #[must_use]
    pub fn named(destination: impl Into<String>) -> Self {
        Self {
            connection: OnceCell::new(),
            destination: destination.into(),
        }
    }

    /// A writer that talks over `connection` to whoever owns `destination`.
    #[must_use]
    pub fn over(connection: zbus::Connection, destination: impl Into<String>) -> Self {
        Self {
            connection: OnceCell::new_with(Some(connection)),
            destination: destination.into(),
        }
    }

    async fn connection(&self) -> Result<&zbus::Connection, BrightnessError> {
        self.connection
            .get_or_try_init(zbus::Connection::system)
            .await
            .map_err(|error| BrightnessError::Login1(error.to_string()))
    }
}

impl Default for Login1Writer {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl BacklightWriter for Login1Writer {
    async fn write(&self, device: &str, level: u64) -> Result<(), BrightnessError> {
        let level = u32::try_from(level)
            .map_err(|error| BrightnessError::Login1(format!("level {level}: {error}")))?;
        self.connection()
            .await?
            .call_method(
                Some(self.destination.as_str()),
                SESSION_PATH,
                Some(SESSION_INTERFACE),
                "SetBrightness",
                &("backlight", device, level),
            )
            .await
            .map(|_| ())
            .map_err(|error| BrightnessError::Login1(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::block_on;

    #[test]
    fn test_a_level_beyond_what_the_bus_carries_is_refused_before_any_call() {
        let writer = Login1Writer::named("org.example.Nobody");
        let error = block_on(writer.write("bl", u64::MAX)).unwrap_err();
        assert!(error.to_string().contains("level"), "{error}");
    }
}
