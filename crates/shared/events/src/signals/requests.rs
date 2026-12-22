//! The audio requests: one channel for the session, whose receiving end is lent to one audio
//! service at a time.
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::mpsc;

use crate::state::audio::AudioRequest;

/// Whether a service holds the receiving end, so that a request has somewhere to go.
#[derive(Debug, Clone, Copy)]
enum Gate {
    Open,
    Closed,
}

type SharedGate = Arc<Mutex<Gate>>;
type Receiver = Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<AudioRequest>>>;

fn lock(gate: &SharedGate) -> MutexGuard<'_, Gate> {
    gate.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The sending side of the channel, and what a lender is made of.
#[derive(Debug)]
pub(super) struct AudioRequests {
    sender: mpsc::UnboundedSender<AudioRequest>,
    receiver: Receiver,
    gate: SharedGate,
}

impl AudioRequests {
    pub(super) fn new() -> Self {
        let (sender, receiver) = mpsc::unbounded_channel();
        Self {
            sender,
            receiver: Arc::new(tokio::sync::Mutex::new(receiver)),
            gate: Arc::new(Mutex::new(Gate::Closed)),
        }
    }

    /// Queues `request` while the receiving end is lent, and drops it otherwise.
    pub(super) fn send(&self, request: AudioRequest) {
        // Held while sending, so a loan being returned cannot leave the request behind.
        let gate = lock(&self.gate);
        match *gate {
            Gate::Open => {
                let _ = self.sender.send(request);
            }
            Gate::Closed => log_dropped(request),
        }
    }

    pub(super) fn lender(&self) -> AudioRequestLender {
        AudioRequestLender {
            receiver: Arc::clone(&self.receiver),
            gate: Arc::clone(&self.gate),
        }
    }
}

/// Lends the receiving end of the audio requests.
#[derive(Debug)]
pub struct AudioRequestLender {
    receiver: Receiver,
    gate: SharedGate,
}

impl AudioRequestLender {
    /// Waits for the previous loan to be returned, then starts queueing requests for this one.
    pub async fn borrow(self) -> AudioRequestLoan {
        let receiver = self.receiver.lock_owned().await;
        *lock(&self.gate) = Gate::Open;
        AudioRequestLoan {
            receiver,
            gate: self.gate,
        }
    }
}

/// The audio requests while one service holds them; dropping it stops the queueing and discards
/// what was not received.
#[derive(Debug)]
pub struct AudioRequestLoan {
    receiver: tokio::sync::OwnedMutexGuard<mpsc::UnboundedReceiver<AudioRequest>>,
    gate: SharedGate,
}

impl AudioRequestLoan {
    /// The next request; `None` once the hub is gone.
    pub async fn recv(&mut self) -> Option<AudioRequest> {
        self.receiver.recv().await
    }
}

impl Drop for AudioRequestLoan {
    fn drop(&mut self) {
        let mut gate = lock(&self.gate);
        *gate = Gate::Closed;
        while self.receiver.try_recv().is_ok() {}
        drop(gate);
    }
}

/// Logs that a request was made while no audio service was there to take it.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_dropped(request: AudioRequest) {
    tracing::debug!("No audio service is running, so {request:?} is dropped");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::audio::{AudioChange, AudioTarget};
    use futures_util::FutureExt;

    fn request(percent: i64) -> AudioRequest {
        AudioRequest::new(AudioTarget::Sink, AudioChange::SetVolume(percent))
    }

    fn next(loan: &mut AudioRequestLoan) -> Option<AudioRequest> {
        loan.recv().now_or_never().flatten()
    }

    #[test]
    fn test_only_requests_made_during_a_loan_are_received() {
        let requests = AudioRequests::new();
        requests.send(request(1));
        let mut first = requests.lender().borrow().now_or_never().expect("free");
        requests.send(request(2));
        assert_eq!(next(&mut first), Some(request(2)));
        requests.send(request(3));
        drop(first);
        requests.send(request(4));
        let mut second = requests.lender().borrow().now_or_never().expect("returned");
        assert_eq!(next(&mut second), None);
        requests.send(request(5));
        assert_eq!(next(&mut second), Some(request(5)));
    }

    #[test]
    fn test_a_second_borrower_waits_for_the_first_to_return() {
        let requests = AudioRequests::new();
        let first = requests.lender().borrow().now_or_never().expect("free");
        assert!(requests.lender().borrow().now_or_never().is_none());
        drop(first);
        assert!(requests.lender().borrow().now_or_never().is_some());
    }
}
