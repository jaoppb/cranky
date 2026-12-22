//! The audio service: follows the default devices of one server, reconnecting when it goes.
use std::convert::Infallible;
use std::pin::pin;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use cranky_events::signals::{AudioRequestLender, AudioRequestLoan, SignalHub};
use cranky_events::state::audio::{AudioRequest, AudioState};

use crate::domain::model::{Acceptance, Model, Sent};
use crate::ports::{AudioError, AudioServer, AudioSession, Outcome};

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

    /// Follows the server until the task is aborted, retrying with a growing wait, and carries
    /// out the requests `lender` lends; it returns only when the server's address is refused.
    pub async fn run(self, lender: AudioRequestLender) {
        let mut inbox = Inbox {
            requests: lender.borrow().await,
            model: Model::default(),
        };
        let mut outage = Outage::new();
        let mut error = self.session(&mut outage, &mut inbox).await;
        while !matches!(error, AudioError::RefusedAddress) {
            inbox.during(outage.wait(&error)).await;
            error = self.session(&mut outage, &mut inbox).await;
        }
        log_refused(&error);
        drop(inbox);
    }

    /// Opens one session and follows it until it fails, publishing the default state and
    /// returning why. A session that stayed up long enough ends the outage.
    async fn session(&self, outage: &mut Outage, inbox: &mut Inbox) -> AudioError {
        let error = match inbox.during(self.server.connect()).await {
            Ok(session) => self.followed((session, outage), inbox).await,
            Err(error) => error,
        };
        inbox.model = Model::default();
        self.publish(AudioState::default());
        error
    }

    /// Follows a connected session until it fails, returning why.
    async fn followed(
        &self,
        (session, outage): (Box<dyn AudioSession>, &mut Outage),
        inbox: &mut Inbox,
    ) -> AudioError {
        log_connected();
        let since = Instant::now();
        let Err(error) = self.follow(session, inbox).await;
        if since.elapsed() >= STABLE {
            *outage = Outage::new();
        }
        error
    }

    /// Reads the defaults, then sends each asked change followed by a read, and reads after
    /// each announced change, until one of them fails.
    async fn follow(
        &self,
        mut session: Box<dyn AudioSession>,
        inbox: &mut Inbox,
    ) -> Result<Infallible, AudioError> {
        self.read(&mut session, inbox).await?;
        loop {
            self.turn(&mut session, inbox).await?;
        }
    }

    /// Sends the next asked change, or waits for something to happen, and reads after a change
    /// sent or announced.
    async fn turn(
        &self,
        session: &mut Box<dyn AudioSession>,
        inbox: &mut Inbox,
    ) -> Result<(), AudioError> {
        if let Some(sent) = inbox.model.next_write() {
            inbox.send(session, sent).await?;
        } else if matches!(inbox.wait(session).await?, Wake::Request) {
            return Ok(());
        }
        self.read(session, inbox).await
    }

    /// Reads the defaults into the model and publishes them.
    async fn read(
        &self,
        session: &mut Box<dyn AudioSession>,
        inbox: &mut Inbox,
    ) -> Result<(), AudioError> {
        let (sink, source) = inbox.during(session.defaults()).await?;
        inbox.model.read(sink.as_ref(), source.as_ref());
        self.publish(AudioState::connected(sink, source));
        Ok(())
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

/// The requests and the model they change. Requests are received whatever the service is
/// waiting for, so none queues up to be replayed later.
struct Inbox {
    requests: AudioRequestLoan,
    model: Model,
}

/// What ended an idle wait.
enum Wake {
    Request,
    Changed,
}

impl Inbox {
    fn accept(&mut self, request: AudioRequest) {
        if self.model.accept(request) == Acceptance::NoDevice {
            log_no_device(request);
        }
    }

    /// Runs `work` to its end, accepting requests meanwhile.
    async fn during<T>(&mut self, work: impl Future<Output = T>) -> T {
        let mut work = pin!(work);
        loop {
            tokio::select! {
                biased;
                Some(request) = self.requests.recv() => self.accept(request),
                output = &mut work => return output,
            }
        }
    }

    /// Waits for a request or for the server to announce a change.
    async fn wait(&mut self, session: &mut Box<dyn AudioSession>) -> Result<Wake, AudioError> {
        tokio::select! {
            biased;
            Some(request) = self.requests.recv() => {
                self.accept(request);
                Ok(Wake::Request)
            }
            changed = session.changed() => changed.map(|()| Wake::Changed),
        }
    }

    /// Sends one change and waits for the server's answer.
    async fn send(
        &mut self,
        session: &mut Box<dyn AudioSession>,
        sent: Sent,
    ) -> Result<(), AudioError> {
        if self.during(session.set(sent.write())).await? == Outcome::Refused {
            log_refused_write(sent);
            self.model.refused(sent);
        }
        Ok(())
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

/// Logs that a request names a device the server has not given.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_no_device(request: AudioRequest) {
    tracing::debug!("There is no such audio device, so {request:?} is dropped");
}

/// Logs that the server refused a change.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_refused_write(sent: Sent) {
    tracing::debug!("The audio server refused {:?}", sent.write());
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
