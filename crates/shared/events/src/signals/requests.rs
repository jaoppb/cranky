//! The requests a service carries out (audio, notifications): one channel each for the session,
//! whose receiving end is lent to one service at a time.
use std::fmt;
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
type Receiver<T> = Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<T>>>;

fn lock(gate: &SharedGate) -> MutexGuard<'_, Gate> {
    gate.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The sending side of one channel, and what a lender is made of.
#[derive(Debug)]
pub(super) struct Requests<T> {
    service: &'static str,
    sender: mpsc::UnboundedSender<T>,
    receiver: Receiver<T>,
    gate: SharedGate,
}

impl<T: fmt::Debug> Requests<T> {
    /// A channel for the requests of the `service` service, lent to nobody yet.
    pub(super) fn new(service: &'static str) -> Self {
        let (sender, receiver) = mpsc::unbounded_channel();
        Self {
            service,
            sender,
            receiver: Arc::new(tokio::sync::Mutex::new(receiver)),
            gate: Arc::new(Mutex::new(Gate::Closed)),
        }
    }

    /// Queues `request` while the receiving end is lent, and drops it otherwise.
    pub(super) fn send(&self, request: T) {
        // Held while sending, so a loan being returned cannot leave the request behind.
        let gate = lock(&self.gate);
        match *gate {
            Gate::Open => {
                let _ = self.sender.send(request);
            }
            Gate::Closed => log_dropped(self.service, &request),
        }
    }

    pub(super) fn lender(&self) -> RequestLender<T> {
        RequestLender {
            receiver: Arc::clone(&self.receiver),
            gate: Arc::clone(&self.gate),
        }
    }
}

/// Lends the receiving end of a channel of requests.
#[derive(Debug)]
pub struct RequestLender<T> {
    receiver: Receiver<T>,
    gate: SharedGate,
}

impl<T> RequestLender<T> {
    /// Waits for the previous loan to be returned, then starts queueing requests for this one.
    pub async fn borrow(self) -> RequestLoan<T> {
        let receiver = self.receiver.lock_owned().await;
        *lock(&self.gate) = Gate::Open;
        RequestLoan {
            receiver,
            gate: self.gate,
        }
    }
}

/// The requests while one service holds them; dropping it stops the queueing and discards what
/// was not received.
#[derive(Debug)]
pub struct RequestLoan<T> {
    receiver: tokio::sync::OwnedMutexGuard<mpsc::UnboundedReceiver<T>>,
    gate: SharedGate,
}

impl<T> RequestLoan<T> {
    /// The next request; `None` once the hub is gone.
    pub async fn recv(&mut self) -> Option<T> {
        self.receiver.recv().await
    }
}

impl<T> Drop for RequestLoan<T> {
    fn drop(&mut self) {
        let mut gate = lock(&self.gate);
        *gate = Gate::Closed;
        while self.receiver.try_recv().is_ok() {}
        drop(gate);
    }
}

/// Lends the receiving end of the audio requests.
pub type AudioRequestLender = RequestLender<AudioRequest>;

/// The audio requests while one service holds them.
pub type AudioRequestLoan = RequestLoan<AudioRequest>;

/// Logs that a request was made while no `service` service was there to take it.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_dropped(service: &str, request: &impl fmt::Debug) {
    tracing::debug!("No {service} service is running, so {request:?} is dropped");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::audio::{AudioChange, AudioTarget};
    use crate::state::notifications::NotificationRequest;
    use futures_util::FutureExt;

    fn audio(percent: i64) -> AudioRequest {
        AudioRequest::new(AudioTarget::Sink, AudioChange::SetVolume(percent))
    }

    fn next<T>(loan: &mut RequestLoan<T>) -> Option<T> {
        loan.recv().now_or_never().flatten()
    }

    /// Asserts that of five requests only those made during a loan are received.
    fn only_requests_made_during_a_loan_are_received<T>(request: fn(u8) -> T)
    where
        T: fmt::Debug + PartialEq,
    {
        let requests = Requests::new("test");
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

    /// Asserts that a second borrower gets the channel only once the first returned it.
    fn a_second_borrower_waits_for_the_first_to_return<T: fmt::Debug>() {
        let requests = Requests::<T>::new("test");
        let first = requests.lender().borrow().now_or_never().expect("free");
        assert!(requests.lender().borrow().now_or_never().is_none());
        drop(first);
        assert!(requests.lender().borrow().now_or_never().is_some());
    }

    #[test]
    fn test_only_requests_made_during_a_loan_are_received() {
        only_requests_made_during_a_loan_are_received(|percent| audio(i64::from(percent)));
        only_requests_made_during_a_loan_are_received(|id| {
            NotificationRequest::Dismiss(u32::from(id))
        });
    }

    #[test]
    fn test_a_second_borrower_waits_for_the_first_to_return() {
        a_second_borrower_waits_for_the_first_to_return::<AudioRequest>();
        a_second_borrower_waits_for_the_first_to_return::<NotificationRequest>();
    }

    #[test]
    fn test_a_dropped_request_is_logged_with_its_service() {
        let logs = cranky_test_utils::capture_logs(|| {
            Requests::new("audio").send(audio(1));
            Requests::new("notification").send(NotificationRequest::Clear);
        });
        assert!(logs.contains("No audio service is running"), "{logs}");
        assert!(
            logs.contains("No notification service is running, so Clear is dropped"),
            "{logs}"
        );
    }
}
