//! What the audio service needs from an audio server.
use async_trait::async_trait;
use cranky_events::state::audio::AudioDevice;
use thiserror::Error;

/// The default output device and the default input device, each `None` when there is none.
pub type Defaults = (Option<AudioDevice>, Option<AudioDevice>);

/// Why an audio server cannot be used.
#[derive(Debug, Error)]
pub enum AudioError {
    /// The configured address is not a local Unix socket; retrying cannot help.
    #[error("PULSE_SERVER is not a local Unix socket, so it is not used")]
    RefusedAddress,
    /// The server rejected the cookie.
    #[error("the audio server refused the authentication")]
    Authentication,
    /// The server did not answer in time.
    #[error("the audio server did not answer in time")]
    Timeout,
    /// The connection could not be made, failed or ended.
    #[error("the connection to the audio server failed: {0}")]
    Connection(String),
}

/// An audio server that sessions can be opened on.
#[async_trait]
pub trait AudioServer: Send + Sync {
    /// Connects and authenticates.
    ///
    /// # Errors
    ///
    /// Returns [`AudioError`] when no session could be opened.
    async fn connect(&self) -> Result<Box<dyn AudioSession>, AudioError>;
}

/// One connection to an audio server; dropping it closes it.
#[async_trait]
pub trait AudioSession: Send {
    /// Reads both default devices.
    ///
    /// # Errors
    ///
    /// Returns [`AudioError`] when the connection can no longer be used.
    async fn defaults(&mut self) -> Result<Defaults, AudioError>;

    /// Waits until the server announces a change; announcements made since the last call are
    /// reported once.
    ///
    /// # Errors
    ///
    /// Returns [`AudioError`] when the connection ended.
    async fn changed(&mut self) -> Result<(), AudioError>;
}
