//! A scripted [`NotificationBus`] that records when it was connected to and what it was told.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use cranky_events::state::notifications::Invocation;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::domain::close::Close;
use crate::domain::incoming::Incoming;
use crate::ports::{
    Arrival, BusError, BusEvent, CloseAnswer, CloseAsked, NotificationBus, NotificationSession,
    Ownership,
};

/// How a session treats what it is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Answering {
    /// Takes it.
    #[default]
    Normally,
    /// Fails it.
    Failing,
    /// Never returns.
    Never,
}

/// One thing a session was told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    /// That a notification closed.
    Closed(Close),
    /// That the action of this key ran, on the notification of this number.
    Invoked(u32, String),
    /// The activation token, ahead of that action.
    Token(u32, String),
}

/// What a session was asked to do.
#[derive(Debug, Default)]
struct Record {
    told: Vec<Told>,
    releases: usize,
    waits: usize,
    answering: Answering,
}

type Events = mpsc::UnboundedReceiver<Result<BusEvent, BusError>>;

/// A bus that opens the sessions, or fails the connections, it was given, in order; once they run
/// out every connection fails.
#[derive(Debug, Clone, Default)]
pub struct FakeBus {
    outcomes: Arc<Mutex<VecDeque<Result<FakeSession, BusError>>>>,
    connects: Arc<Mutex<Vec<Instant>>>,
}

/// The test's side of one session.
#[derive(Debug)]
pub struct FakeSessionHandle {
    events: mpsc::UnboundedSender<Result<BusEvent, BusError>>,
    record: Arc<Mutex<Record>>,
}

/// The service's side of one session.
#[derive(Debug)]
struct FakeSession {
    events: Events,
    record: Arc<Mutex<Record>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FakeBus {
    /// Makes the next connection fail.
    pub fn refuse(&self) {
        let error = BusError::Connection("refused".into());
        lock(&self.outcomes).push_back(Err(error));
    }

    /// Makes the next connection open a session.
    #[must_use]
    pub fn accept(&self) -> FakeSessionHandle {
        let (events, received) = mpsc::unbounded_channel();
        let record = Arc::new(Mutex::new(Record::default()));
        lock(&self.outcomes).push_back(Ok(FakeSession {
            events: received,
            record: Arc::clone(&record),
        }));
        FakeSessionHandle { events, record }
    }

    /// When each connection was attempted.
    #[must_use]
    pub fn connects(&self) -> Vec<Instant> {
        lock(&self.connects).clone()
    }
}

impl FakeSessionHandle {
    fn push(&self, event: BusEvent) {
        let _ = self.events.send(Ok(event));
    }

    /// Sends `incoming`, and returns where its number is answered.
    #[must_use]
    pub fn arrive(&self, incoming: Incoming) -> oneshot::Receiver<u32> {
        let (arrival, answered) = Arrival::new(incoming);
        self.push(BusEvent::Arrived(arrival));
        answered
    }

    /// Asks for `id` to be closed, and returns where that is answered.
    #[must_use]
    pub fn ask_close(&self, id: u32) -> oneshot::Receiver<CloseAnswer> {
        let (asked, answered) = CloseAsked::new(id);
        self.push(BusEvent::CloseAsked(asked));
        answered
    }

    /// Says who has the name.
    pub fn name(&self, ownership: Ownership) {
        self.push(BusEvent::Name(ownership));
    }

    /// Ends the connection.
    pub fn end(&self) {
        let _ = self
            .events
            .send(Err(BusError::Connection("the bus went away".into())));
    }

    /// Changes how the session treats what it is told from now on.
    pub fn answer(&self, answering: Answering) {
        lock(&self.record).answering = answering;
    }

    /// The closes told so far.
    #[must_use]
    pub fn closes(&self) -> Vec<Close> {
        let close = |told: &Told| match told {
            Told::Closed(close) => Some(*close),
            Told::Invoked(..) | Told::Token(..) => None,
        };
        lock(&self.record).told.iter().filter_map(close).collect()
    }

    /// The closes and actions told so far, in order.
    #[must_use]
    pub fn told(&self) -> Vec<Told> {
        lock(&self.record).told.clone()
    }

    /// How often the name was given up.
    #[must_use]
    pub fn releases(&self) -> usize {
        lock(&self.record).releases
    }

    /// How often the service began to wait for an event, which it does each time it wakes.
    #[must_use]
    pub fn waits(&self) -> usize {
        lock(&self.record).waits
    }
}

/// Fails or never returns, as `answering` says.
async fn answer(answering: Answering) -> Result<(), BusError> {
    match answering {
        Answering::Normally => Ok(()),
        Answering::Failing => Err(BusError::Connection("failed".into())),
        Answering::Never => std::future::pending().await,
    }
}

#[async_trait]
impl NotificationBus for FakeBus {
    async fn connect(&self) -> Result<Box<dyn NotificationSession>, BusError> {
        lock(&self.connects).push(Instant::now());
        let next = lock(&self.outcomes).pop_front();
        let session = next.unwrap_or_else(|| Err(BusError::Connection("nothing".into())))?;
        Ok(Box::new(session))
    }
}

#[async_trait]
impl NotificationSession for FakeSession {
    async fn next(&mut self) -> Result<BusEvent, BusError> {
        {
            let waits = &mut lock(&self.record).waits;
            *waits = waits.saturating_add(1);
        }
        match self.events.recv().await {
            Some(event) => event,
            None => std::future::pending().await,
        }
    }

    async fn closed(&mut self, close: Close) -> Result<(), BusError> {
        let answering = lock(&self.record).answering;
        answer(answering).await?;
        lock(&self.record).told.push(Told::Closed(close));
        Ok(())
    }

    async fn invoked(&mut self, invocation: &Invocation) -> Result<(), BusError> {
        let answering = lock(&self.record).answering;
        answer(answering).await?;
        let id = invocation.id();
        let token = invocation.token().map(|token| token.as_str().to_owned());
        let mut notices: Vec<Told> = token
            .map(|token| Told::Token(id, token))
            .into_iter()
            .collect();
        notices.push(Told::Invoked(id, invocation.key().to_owned()));
        lock(&self.record).told.extend(notices);
        Ok(())
    }

    async fn release(&mut self) -> Result<(), BusError> {
        let answering = lock(&self.record).answering;
        answer(answering).await?;
        let releases = &mut lock(&self.record).releases;
        *releases = releases.saturating_add(1);
        Ok(())
    }
}
