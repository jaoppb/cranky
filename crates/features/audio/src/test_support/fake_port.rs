//! A scripted [`AudioServer`] that records when it was connected to and what it was asked to
//! change.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;

use crate::domain::model::Write;
use crate::ports::{AudioError, AudioServer, AudioSession, Defaults, Outcome};

/// The reads still to be made, and the wake for a session waiting for one.
#[derive(Debug, Default)]
struct Reads {
    queued: Mutex<VecDeque<Result<Defaults, AudioError>>>,
    pushed: Notify,
}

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
    reads: Arc<Reads>,
    writes: Arc<Mutex<Vec<Write>>>,
    answers: mpsc::UnboundedSender<Result<Outcome, AudioError>>,
}

/// The service's side of one session. A read waits until the test has given one, and a write
/// until the test has answered it.
#[derive(Debug)]
struct FakeSession {
    changes: mpsc::UnboundedReceiver<Result<(), AudioError>>,
    reads: Arc<Reads>,
    writes: Arc<Mutex<Vec<Write>>>,
    answers: mpsc::UnboundedReceiver<Result<Outcome, AudioError>>,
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
        let (answers, answered) = mpsc::unbounded_channel();
        let reads = Arc::new(Reads {
            queued: Mutex::new(reads.into()),
            pushed: Notify::new(),
        });
        let writes = Arc::new(Mutex::new(Vec::new()));
        lock(&self.outcomes).push_back(Ok(FakeSession {
            changes: received,
            reads: Arc::clone(&reads),
            writes: Arc::clone(&writes),
            answers: answered,
        }));
        FakeSessionHandle {
            changes,
            reads,
            writes,
            answers,
        }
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

    /// Gives one more read.
    pub fn read(&self, read: Result<Defaults, AudioError>) {
        lock(&self.reads.queued).push_back(read);
        self.reads.pushed.notify_one();
    }

    /// How many of the reads are still to be made.
    #[must_use]
    pub fn unread(&self) -> usize {
        lock(&self.reads.queued).len()
    }

    /// Answers the oldest unanswered write, or the next one.
    pub fn answer(&self, answer: Result<Outcome, AudioError>) {
        let _ = self.answers.send(answer);
    }

    /// The writes asked for so far.
    #[must_use]
    pub fn writes(&self) -> Vec<Write> {
        lock(&self.writes).clone()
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
        loop {
            let next = lock(&self.reads.queued).pop_front();
            if let Some(read) = next {
                return read;
            }
            self.reads.pushed.notified().await;
        }
    }

    async fn set(&mut self, write: Write) -> Result<Outcome, AudioError> {
        lock(&self.writes).push(write);
        match self.answers.recv().await {
            Some(answer) => answer,
            None => std::future::pending().await,
        }
    }

    async fn changed(&mut self) -> Result<(), AudioError> {
        match self.changes.recv().await {
            Some(change) => change,
            None => std::future::pending().await,
        }
    }
}
