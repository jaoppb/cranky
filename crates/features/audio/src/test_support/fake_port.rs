//! A scripted [`AudioServer`] that records when it was connected to.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::ports::{AudioError, AudioServer, AudioSession, Defaults};

type Reads = Arc<Mutex<VecDeque<Result<Defaults, AudioError>>>>;

/// A server that opens the sessions, or fails the connections, it was given, in order; once they
/// run out every connection fails.
#[derive(Debug, Clone, Default)]
pub struct FakeAudio {
    outcomes: Arc<Mutex<VecDeque<Result<FakeSession, AudioError>>>>,
    connects: Arc<Mutex<Vec<Instant>>>,
}

/// The test's side of one session.
#[derive(Debug)]
pub struct FakeSessionHandle {
    changes: mpsc::UnboundedSender<Result<(), AudioError>>,
    reads: Reads,
}

/// The service's side of one session.
#[derive(Debug)]
struct FakeSession {
    changes: mpsc::UnboundedReceiver<Result<(), AudioError>>,
    reads: Reads,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FakeAudio {
    /// Makes the next connection fail with `error`.
    pub fn refuse(&self, error: AudioError) {
        lock(&self.outcomes).push_back(Err(error));
    }

    /// Makes the next connection open a session that reads `reads`, in order.
    #[must_use]
    pub fn accept(&self, reads: Vec<Result<Defaults, AudioError>>) -> FakeSessionHandle {
        let (changes, received) = mpsc::unbounded_channel();
        let reads: Reads = Arc::new(Mutex::new(reads.into()));
        lock(&self.outcomes).push_back(Ok(FakeSession {
            changes: received,
            reads: Arc::clone(&reads),
        }));
        FakeSessionHandle { changes, reads }
    }

    /// When each connection was attempted.
    #[must_use]
    pub fn connects(&self) -> Vec<Instant> {
        lock(&self.connects).clone()
    }
}

impl FakeSessionHandle {
    /// Announces a change.
    pub fn change(&self) {
        let _ = self.changes.send(Ok(()));
    }

    /// Ends the session with `error`.
    pub fn end(&self, error: AudioError) {
        let _ = self.changes.send(Err(error));
    }

    /// How many of the reads are still to be made.
    #[must_use]
    pub fn unread(&self) -> usize {
        lock(&self.reads).len()
    }
}

#[async_trait]
impl AudioServer for FakeAudio {
    async fn connect(&self) -> Result<Box<dyn AudioSession>, AudioError> {
        lock(&self.connects).push(Instant::now());
        let next = lock(&self.outcomes).pop_front();
        let session = next.unwrap_or_else(|| Err(AudioError::Connection("nothing".into())))?;
        Ok(Box::new(session))
    }
}

#[async_trait]
impl AudioSession for FakeSession {
    async fn defaults(&mut self) -> Result<Defaults, AudioError> {
        let next = lock(&self.reads).pop_front();
        next.unwrap_or_else(|| Err(AudioError::Connection("no more reads".into())))
    }

    async fn changed(&mut self) -> Result<(), AudioError> {
        match self.changes.recv().await {
            Some(change) => change,
            None => std::future::pending().await,
        }
    }
}
