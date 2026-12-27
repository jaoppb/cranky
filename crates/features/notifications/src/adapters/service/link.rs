//! The connection to the session bus: opening it, and waiting longer after each failure.
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use cranky_events::state::notifications::Invocation;
use tokio::time::Instant;

use crate::domain::close::Close;
use crate::ports::{BusError, BusEvent, NotificationBus, NotificationSession};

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

type Session = Box<dyn NotificationSession>;
type Opening = Pin<Box<dyn Future<Output = Result<Session, BusError>> + Send>>;

/// The session, or the attempt to open one.
enum State {
    Opening(Opening),
    Open { session: Session, since: Instant },
}

/// What the link has to tell.
pub(super) enum News {
    Opened(Session),
    Event(BusEvent),
    Failed(BusError),
}

/// The connection to the bus, opened again whenever it fails.
pub(super) struct Link {
    bus: Arc<dyn NotificationBus>,
    state: State,
    outage: Outage,
}

impl Link {
    /// A link that opens its first session at once.
    pub(super) fn new(bus: Arc<dyn NotificationBus>) -> Self {
        let state = State::Opening(open_after(Arc::clone(&bus), Duration::ZERO));
        Self {
            bus,
            state,
            outage: Outage::new(),
        }
    }

    /// Waits for the session's next event, or for the attempt to open one to end. Cancel safe;
    /// the caller must answer [`News::Opened`] and [`News::Failed`] with [`Link::opened`] and
    /// [`Link::failed`] before waiting again.
    pub(super) async fn next(&mut self) -> News {
        match &mut self.state {
            State::Open { session, .. } => {
                session.next().await.map_or_else(News::Failed, News::Event)
            }
            State::Opening(opening) => opening.await.map_or_else(News::Failed, News::Opened),
        }
    }

    pub(super) fn opened(&mut self, session: Session) {
        let since = Instant::now();
        self.state = State::Open { session, since };
    }

    /// Drops the session, if there is one, and opens another after a wait.
    pub(super) fn failed(&mut self, error: &BusError) {
        if let State::Open { since, .. } = self.state
            && since.elapsed() >= STABLE
        {
            self.outage = Outage::new();
        }
        let wait = self.outage.failed(error);
        self.state = State::Opening(open_after(Arc::clone(&self.bus), wait));
    }

    /// Says that `close` happened; a failure is not retried.
    pub(super) async fn closed(&mut self, close: Close) {
        if let State::Open { session, .. } = &mut self.state
            && let Err(error) = session.closed(close).await
        {
            log_unsent(close, &error);
        }
    }

    /// Says that the action of `invocation` ran; a failure is not retried.
    pub(super) async fn invoked(&mut self, invocation: &Invocation) {
        if let State::Open { session, .. } = &mut self.state
            && let Err(error) = session.invoked(invocation.id(), invocation.key()).await
        {
            log_action_unsent(invocation.id(), &error);
        }
    }

    /// Gives the name up, if there is a session.
    pub(super) async fn release(&mut self) {
        if let State::Open { session, .. } = &mut self.state
            && let Err(error) = session.release().await
        {
            log_unreleased(&error);
        }
    }
}

/// Opens a session once `wait` has passed.
fn open_after(bus: Arc<dyn NotificationBus>, wait: Duration) -> Opening {
    Box::pin(async move {
        tokio::time::sleep(wait).await;
        bus.connect().await
    })
}

/// How far into an outage the link is.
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

    /// Warns about `error` if this outage has not been warned about, and returns how long to
    /// wait, longer each time.
    fn failed(&mut self, error: &BusError) -> Duration {
        if matches!(self.warning, Warning::Due) {
            log_unavailable(error);
            self.warning = Warning::Given;
        }
        let wait = self.next_wait;
        self.next_wait = wait.saturating_mul(2).min(LONGEST_WAIT);
        wait
    }
}

/// Logs that the bus cannot be used and will be tried again.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unavailable(error: &BusError) {
    tracing::warn!("Notifications are unavailable, retrying: {error}");
}

/// Logs that the bus could not be told of a close.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unsent(close: Close, error: &BusError) {
    tracing::debug!(
        "The close of notification {} was not sent: {error}",
        close.id()
    );
}

/// Logs that the bus could not be told of an action, by the number alone.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_action_unsent(id: u32, error: &BusError) {
    tracing::debug!("The action of notification {id} was not sent: {error}");
}

/// Logs that the name could not be given up.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unreleased(error: &BusError) {
    tracing::debug!("The notification name was not released: {error}");
}
