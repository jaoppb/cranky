//! One save of a file arrives as several events: the reloads they ask for are gathered for a
//! moment, and each is passed on once.

use crate::app::commands::SystemCommand;
use std::time::Duration;
use tokio::sync::mpsc;

/// How long after the first reload of a burst the others are waited for.
const WINDOW: Duration = Duration::from_millis(100);
/// How many requests may wait to be gathered.
const CAPACITY: usize = 256;

/// A sender whose commands reach `system_tx` once per burst, each distinct one once, in the
/// order they first came. Its thread ends when every clone of the sender is dropped.
pub(super) fn coalesced(system_tx: mpsc::Sender<SystemCommand>) -> mpsc::Sender<SystemCommand> {
    let (sender, requests) = mpsc::channel(CAPACITY);
    std::thread::spawn(move || forward(requests, &system_tx));
    sender
}

/// Passes each burst of `requests` on to `system_tx`, until either end closes.
fn forward(mut requests: mpsc::Receiver<SystemCommand>, system_tx: &mpsc::Sender<SystemCommand>) {
    while let Some(first) = requests.blocking_recv() {
        std::thread::sleep(WINDOW);
        let sent = gathered(first, &mut requests)
            .into_iter()
            .try_for_each(|command| system_tx.blocking_send(command));
        if sent.is_err() {
            return;
        }
    }
}

/// `first` and what is waiting in `requests`, each distinct command once.
fn gathered(
    first: SystemCommand,
    requests: &mut mpsc::Receiver<SystemCommand>,
) -> Vec<SystemCommand> {
    let mut commands = vec![first];
    while let Ok(command) = requests.try_recv() {
        if !commands.contains(&command) {
            commands.push(command);
        }
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reload(name: &str) -> SystemCommand {
        SystemCommand::ReloadImage(name.to_owned())
    }

    #[test]
    fn test_a_burst_of_requests_is_passed_on_once_each() {
        let (system_tx, mut system_rx) = mpsc::channel(16);
        let sender = coalesced(system_tx);
        for name in ["a", "b", "a", "a", "b"] {
            sender.try_send(reload(name)).unwrap();
        }
        drop(sender);

        let received: Vec<SystemCommand> =
            std::iter::from_fn(|| system_rx.blocking_recv()).collect();

        assert_eq!(received, [reload("a"), reload("b")]);
    }

    #[test]
    fn test_a_later_request_is_passed_on_again() {
        let (system_tx, mut system_rx) = mpsc::channel(16);
        let sender = coalesced(system_tx);
        sender.try_send(reload("a")).unwrap();
        assert_eq!(system_rx.blocking_recv(), Some(reload("a")));

        sender.try_send(reload("a")).unwrap();

        assert_eq!(system_rx.blocking_recv(), Some(reload("a")));
    }
}
