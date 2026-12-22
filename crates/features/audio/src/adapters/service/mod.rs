//! The audio service: follows the default devices of one server, reconnecting when it goes.
use std::convert::Infallible;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use cranky_events::signals::SignalHub;
use cranky_events::state::audio::AudioState;

use crate::ports::{AudioError, AudioServer, AudioSession};

/// The wait before the first reconnection.
const FIRST_WAIT: Duration = if cfg!(test) {
    Duration::from_millis(20)
} else {
    Duration::from_secs(1)
};

/// The longest wait between reconnections.
const LONGEST_WAIT: Duration = if cfg!(test) {
    Duration::from_millis(80)
} else {
    Duration::from_secs(30)
};

/// How long a connection stays up before its loss counts as a new outage.
const STABLE: Duration = if cfg!(test) {
    Duration::from_millis(200)
} else {
    Duration::from_secs(30)
};

/// Keeps the hub's audio state current from the default devices of a server.
pub struct AudioService {
    server: Box<dyn AudioServer>,
    state_tx: watch::Sender<AudioState>,
}

impl std::fmt::Debug for AudioService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AudioService")
            .field("state_tx", &self.state_tx)
            .finish_non_exhaustive()
    }
}

impl AudioService {
    /// A service that reads from `server` and publishes to `hub`.
    #[must_use]
    pub fn new(server: Box<dyn AudioServer>, hub: &SignalHub) -> Self {
        Self {
            server,
            state_tx: hub.audio_tx(),
        }
    }

    /// Follows the server until the task is aborted, retrying with a growing wait; it returns
    /// only when the server's address is refused.
    pub async fn run(self) {
        let mut outage = Outage::new();
        let mut error = self.session(&mut outage).await;
        while !matches!(error, AudioError::RefusedAddress) {
            outage.wait(&error).await;
            error = self.session(&mut outage).await;
        }
        log_refused(&error);
    }

    /// Opens one session and follows it until it fails, publishing the default state and
    /// returning why. A session that stayed up long enough ends the outage.
    async fn session(&self, outage: &mut Outage) -> AudioError {
        let error = match self.server.connect().await {
            Ok(session) => self.followed(session, outage).await,
            Err(error) => error,
        };
        self.publish(AudioState::default());
        error
    }

    /// Follows a connected session until it fails, returning why.
    async fn followed(&self, session: Box<dyn AudioSession>, outage: &mut Outage) -> AudioError {
        log_connected();
        let since = Instant::now();
        let Err(error) = self.follow(session).await;
        if since.elapsed() >= STABLE {
            *outage = Outage::new();
        }
        error
    }

    /// Publishes the defaults now and after each announced change, until one of them fails.
    async fn follow(&self, mut session: Box<dyn AudioSession>) -> Result<Infallible, AudioError> {
        loop {
            self.read(&mut session).await?;
        }
    }

    /// Publishes the defaults, then waits for the next announced change.
    async fn read(&self, session: &mut Box<dyn AudioSession>) -> Result<(), AudioError> {
        let (sink, source) = session.defaults().await?;
        self.publish(AudioState::connected(sink, source));
        session.changed().await
    }

    /// Publishes `state`, waking the modules only when it differs from the published one.
    fn publish(&self, state: AudioState) {
        self.state_tx.send_if_modified(|current| {
            let changed = *current != state;
            *current = state;
            changed
        });
    }
}

/// How far into an outage the service is.
struct Outage {
    next_wait: Duration,
    warning: Warning,
}

/// Whether the current outage was already warned about.
#[derive(Clone, Copy)]
enum Warning {
    Due,
    Given,
}

impl Outage {
    const fn new() -> Self {
        Self {
            next_wait: FIRST_WAIT,
            warning: Warning::Due,
        }
    }

    /// Warns about `error` if this outage has not been warned about, then waits, longer each time.
    async fn wait(&mut self, error: &AudioError) {
        if matches!(self.warning, Warning::Due) {
            log_unavailable(error);
            self.warning = Warning::Given;
        }
        tokio::time::sleep(self.next_wait).await;
        self.next_wait = self.next_wait.saturating_mul(2).min(LONGEST_WAIT);
    }
}

/// Logs that a server was connected to.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_connected() {
    tracing::info!("Connected to the audio server");
}

/// Logs that the audio server is unusable and will be tried again.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unavailable(error: &AudioError) {
    tracing::warn!("Audio is unavailable, retrying: {error}");
}

/// Logs that the server's address is refused and audio stays off.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_refused(error: &AudioError) {
    tracing::warn!("Audio is off: {error}");
}

#[cfg(test)]
mod tests;
