use std::time::Duration;

use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::state::audio::{AudioDevice, AudioState, Availability, Mute};
use cranky_test_utils::{block_on, capture_logs};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use super::{AudioService, FIRST_WAIT, STABLE};
use crate::ports::{AudioError, Defaults};
use crate::test_support::FakeAudio;

const RETRY_WARNING: &str = "Audio is unavailable, retrying";

fn defaults(volume: u32) -> Defaults {
    let sink = AudioDevice::new(("sink".into(), "Sink".into()), volume, Mute::Unmuted);
    (Some(sink), None)
}

fn lost() -> AudioError {
    AudioError::Connection("lost".into())
}

fn start(server: &FakeAudio) -> (JoinHandle<()>, watch::Receiver<AudioState>) {
    let hub = SignalHub::new(Config::default());
    let service = AudioService::new(Box::new(server.clone()), &hub);
    (
        tokio::spawn(service.run(hub.audio_requests())),
        hub.audio_rx(),
    )
}

/// Waits until `done`, for at most five seconds.
async fn until(mut done: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("the condition in time");
}

fn volume(state: &watch::Receiver<AudioState>) -> Option<u32> {
    state.borrow().sink().map(AudioDevice::volume)
}

#[test]
fn test_the_first_read_is_published_and_an_identical_one_wakes_nobody() {
    block_on(async {
        let server = FakeAudio::default();
        let session = server.accept(vec![Ok(defaults(40)), Ok(defaults(40))]);
        let (task, mut state) = start(&server);
        state.changed().await.unwrap();
        assert_eq!(
            state.borrow_and_update().available(),
            Availability::Available
        );
        assert_eq!(volume(&state), Some(40));

        session.change();
        until(|| session.unread() == 0).await;
        tokio::task::yield_now().await;
        assert!(!state.has_changed().unwrap());
        task.abort();
    });
}

#[test]
fn test_an_announced_change_is_read_and_published() {
    block_on(async {
        let server = FakeAudio::default();
        let session = server.accept(vec![Ok(defaults(40)), Ok(defaults(70))]);
        let (task, state) = start(&server);
        until(|| volume(&state) == Some(40)).await;
        session.change();
        until(|| volume(&state) == Some(70)).await;
        task.abort();
    });
}

/// Ends a connected session with `fail` and expects the default state and a new connection.
async fn expect_reconnect(reads: Vec<Result<Defaults, AudioError>>) {
    let server = FakeAudio::default();
    let session = server.accept(reads);
    let (task, state) = start(&server);
    until(|| volume(&state) == Some(40)).await;
    session.change();
    until(|| server.connects().len() == 2).await;
    assert_eq!(*state.borrow(), AudioState::default());
    task.abort();
}

#[test]
fn test_a_failed_read_publishes_the_default_state_and_reconnects() {
    block_on(expect_reconnect(vec![Ok(defaults(40)), Err(lost())]));
}

#[test]
fn test_a_session_that_ends_publishes_the_default_state_and_reconnects() {
    block_on(async {
        let server = FakeAudio::default();
        let session = server.accept(vec![Ok(defaults(40))]);
        let (task, state) = start(&server);
        until(|| volume(&state) == Some(40)).await;
        session.end(lost());
        until(|| server.connects().len() == 2).await;
        assert_eq!(*state.borrow(), AudioState::default());
        task.abort();
    });
}

/// The waits between the first four connections of a server that refuses every one.
async fn waits_between_refusals() -> Vec<Duration> {
    let server = FakeAudio::default();
    let (task, _state) = start(&server);
    until(|| server.connects().len() >= 4).await;
    task.abort();
    let times = server.connects();
    times
        .windows(2)
        .map(|pair| pair[1].duration_since(pair[0]))
        .collect()
}

#[test]
fn test_a_failing_server_is_warned_about_once_and_waited_on_longer_each_time() {
    let mut waits = Vec::new();
    let logs = capture_logs(|| waits = block_on(waits_between_refusals()));
    assert_eq!(logs.matches(RETRY_WARNING).count(), 1, "{logs}");
    for (wait, factor) in waits.iter().zip([1_u32, 2, 4]) {
        assert!(*wait >= FIRST_WAIT * factor, "{waits:?}");
    }
}

/// Connects, keeps the session up for `uptime`, drops it, and waits for the next connection
/// after a second session is dropped too.
async fn two_drops(uptime: Duration) {
    let server = FakeAudio::default();
    let first = server.accept(vec![Ok(defaults(40))]);
    let second = server.accept(vec![Ok(defaults(50))]);
    let (task, state) = start(&server);
    until(|| volume(&state) == Some(40)).await;
    first.end(lost());
    until(|| volume(&state) == Some(50)).await;
    tokio::time::sleep(uptime).await;
    second.end(lost());
    until(|| server.connects().len() == 3).await;
    task.abort();
}

#[test]
fn test_a_connection_that_drops_early_continues_the_outage() {
    let logs = capture_logs(|| block_on(two_drops(Duration::ZERO)));
    assert_eq!(logs.matches(RETRY_WARNING).count(), 1, "{logs}");
    assert_eq!(logs.matches("Connected to the audio server").count(), 2);
}

#[test]
fn test_a_connection_that_stayed_up_starts_a_new_outage_when_it_drops() {
    let logs = capture_logs(|| block_on(two_drops(STABLE + Duration::from_millis(50))));
    assert_eq!(logs.matches(RETRY_WARNING).count(), 2, "{logs}");
}

#[test]
fn test_a_refused_address_is_warned_once_tried_once_and_ends_the_task() {
    let server = FakeAudio::default();
    server.refuse(AudioError::RefusedAddress);
    let logs = capture_logs(|| {
        block_on(async {
            let (task, state) = start(&server);
            task.await.unwrap();
            assert_eq!(*state.borrow(), AudioState::default());
        });
    });
    assert_eq!(server.connects().len(), 1);
    assert_eq!(logs.matches("Audio is off").count(), 1, "{logs}");
}

mod writes;
