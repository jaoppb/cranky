//! The [`AudioServer`] over the `PulseAudio` native protocol on a local Unix socket, which
//! `PipeWire` serves too.
mod connection;
mod cookie;
pub mod framing;
mod mapping;
mod walker;
mod writes;

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use cranky_env::domain::PulseEnvironment;

use crate::domain::address;
use crate::ports::{AudioError, AudioServer, AudioSession};
use connection::Connection;

/// How long connecting, authenticating and subscribing may take together.
const HANDSHAKE_TIMEOUT: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    Duration::from_secs(5)
};

/// A Pulse server, at the socket the environment names.
#[derive(Debug)]
pub struct PulseServer {
    pulse: PulseEnvironment,
    runtime: PathBuf,
}

impl PulseServer {
    /// The server `pulse` names, or the one in the runtime directory `runtime`.
    #[must_use]
    pub fn new(pulse: &PulseEnvironment, runtime: &Path) -> Self {
        Self {
            pulse: pulse.clone(),
            runtime: runtime.to_path_buf(),
        }
    }

    /// Connects to `socket` and does the handshake, however long it takes.
    async fn open(&self, socket: &Path) -> Result<Connection, AudioError> {
        let cookie = cookie::read(self.pulse.cookie_candidates());
        let mut connection = Connection::open(socket).await?;
        connection.handshake(cookie).await?;
        Ok(connection)
    }
}

#[async_trait]
impl AudioServer for PulseServer {
    async fn connect(&self) -> Result<Box<dyn AudioSession>, AudioError> {
        let socket = address::socket(self.pulse.server(), &self.runtime)
            .map_err(|_| AudioError::RefusedAddress)?;
        let connection = tokio::time::timeout(HANDSHAKE_TIMEOUT, self.open(&socket))
            .await
            .map_err(|_| AudioError::Timeout)??;
        Ok(Box::new(connection))
    }
}

#[cfg(test)]
mod tests;
