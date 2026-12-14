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

/// Why a DDC/CI display could not be read or written.
#[derive(Debug, Error)]
pub enum DdcError {
    /// The i2c device could not be opened, usually for lack of permission.
    #[error("no access to the i2c device: {0}")]
    Access(String),
    /// The display does not answer DDC/CI or has no brightness control.
    #[error("the display does not support brightness over DDC/CI: {0}")]
    Unsupported(String),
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

/// The blocking channel to a monitor's DDC/CI brightness control (VCP feature 0x10), over the
/// i2c bus `bus` of `/dev/i2c-<bus>`.
///
/// Calls take tens to hundreds of milliseconds, so they are made off the async runtime.
pub trait DdcTransport: Send + Sync {
    /// The current and the highest brightness of the display on `bus`.
    ///
    /// # Errors
    ///
    /// Returns [`DdcError`] when the bus cannot be opened or the display has no brightness.
    fn read(&self, bus: u32) -> Result<(u16, u16), DdcError>;

    /// Sets the brightness of the display on `bus` to `value`.
    ///
    /// # Errors
    ///
    /// Returns [`DdcError`] when the bus cannot be opened or the display refuses the value.
    fn write(&self, bus: u32, value: u16) -> Result<(), DdcError>;
}
