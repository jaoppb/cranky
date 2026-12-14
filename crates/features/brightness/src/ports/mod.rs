//! What the brightness service needs from the machine: the backlights it reads and the way it
//! writes one.
use async_trait::async_trait;
use thiserror::Error;

use crate::domain::Backlight;

/// Why a backlight could not be changed.
#[derive(Debug, Error)]
pub enum BrightnessError {
    /// The login manager refused or could not be reached.
    #[error("login1 SetBrightness failed: {0}")]
    Login1(String),
    /// The device file could not be written.
    #[error("writing the backlight failed: {0}")]
    Write(String),
}

/// Where the backlights and the outputs are read from.
#[async_trait]
pub trait BacklightSource: Send + Sync {
    /// Every backlight of the machine, at its level now, each with the output its path goes
    /// through when it does.
    async fn backlights(&self) -> Vec<Backlight>;

    /// The names of the outputs of the machine.
    async fn outputs(&self) -> Vec<String>;
}

/// How a backlight is set to a level.
#[async_trait]
pub trait BacklightWriter: Send + Sync {
    /// Sets the backlight `device` to the raw `level`.
    ///
    /// # Errors
    ///
    /// Returns [`BrightnessError`] when the level could not be written.
    async fn write(&self, device: &str, level: u64) -> Result<(), BrightnessError>;
}
