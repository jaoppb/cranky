//! The requests: what is sent to the server, when, and what is dropped.
use std::sync::Arc;

use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::state::audio::{
    AudioChange, AudioDevice, AudioRequest, AudioState, AudioTarget, Mute,
};
use cranky_test_utils::block_on;
use tokio::task::JoinHandle;

use super::{defaults, lost, until};
use crate::adapters::AudioService;
use crate::domain::model::{Setting, Write};
use crate::ports::{AudioError, Defaults, Outcome};
use crate::test_support::{FakeAudio, FakeSessionHandle};

/// A service on a fake server whose first session has read `first`.
struct Setup {
    hub: Arc<SignalHub>,
    server: FakeAudio,
    session: FakeSessionHandle,
    task: JoinHandle<()>,
}

impl Drop for Setup {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Setup {
    async fn connected(first: Defaults) -> Self {
        let hub = Arc::new(SignalHub::new(Config::default()));
        let server = FakeAudio::default();
        let session = server.accept(vec![Ok(first)]);
        let service = AudioService::new(Box::new(server.clone()), &hub);
        let task = tokio::spawn(service.run(hub.audio_requests()));
        let state = hub.audio_rx();
        until(|| state.borrow().sink().is_some()).await;
        Self {
            hub,
            server,
            session,
            task,
        }
    }

    fn ask(&self, change: AudioChange) {
        let request = AudioRequest::new(AudioTarget::Sink, change);
        self.hub.request_audio(request);
    }

    /// Lets the service take in what was asked.
    async fn settle(&self) {
        for _ in 0..16 {
            tokio::task::yield_now().await;
        }
    }

    /// Waits for the write number `count` and returns it.
    async fn write(&self, count: usize) -> Setting {
        until(|| self.session.writes().len() >= count).await;
        let writes = self.session.writes();
        writes.last().copied().map(Write::setting).unwrap()
    }

    fn apply(&self) {
        self.session.answer(Ok(Outcome::Applied));
    }

    fn sent(&self) -> Vec<Setting> {
        self.session
            .writes()
            .into_iter()
            .map(Write::setting)
            .collect()
    }
}

fn step() -> AudioChange {
    AudioChange::StepVolume(5)
}

fn volumes(percents: &[u32]) -> Vec<Setting> {
    percents.iter().copied().map(Setting::Volume).collect()
}

#[test]
fn test_three_steps_at_once_end_at_the_sum() {
    block_on(async {
        let setup = Setup::connected(defaults(50)).await;
        for _ in 0..3 {
            setup.ask(step());
        }
        setup.write(1).await;
        setup.apply();
        setup.session.read(Ok(defaults(55)));
        setup.write(2).await;
        setup.apply();
        setup.session.read(Ok(defaults(65)));
        setup.settle().await;
        assert_eq!(setup.sent(), volumes(&[55, 65]));
    });
}

/// Answers the write number `count`, asks `then` before the refresh, and lets it read `volume`.
async fn answer_then_ask(setup: &Setup, (count, volume): (usize, u32), then: Option<AudioChange>) {
    setup.write(count).await;
    setup.apply();
    setup.settle().await;
    if let Some(change) = then {
        setup.ask(change);
        setup.settle().await;
    }
    setup.session.read(Ok(defaults(volume)));
}

#[test]
fn test_steps_between_an_answer_and_its_refresh_add_up() {
    block_on(async {
        let setup = Setup::connected(defaults(50)).await;
        setup.ask(step());
        answer_then_ask(&setup, (1, 55), Some(step())).await;
        answer_then_ask(&setup, (2, 60), Some(step())).await;
        answer_then_ask(&setup, (3, 65), None).await;
        setup.settle().await;
        assert_eq!(setup.sent(), volumes(&[55, 60, 65]));
    });
}

#[test]
fn test_requests_behind_a_slow_write_send_only_the_last_value() {
    block_on(async {
        let setup = Setup::connected(defaults(50)).await;
        setup.ask(AudioChange::SetVolume(60));
        setup.write(1).await;
        for percent in [61, 62, 70] {
            setup.ask(AudioChange::SetVolume(percent));
        }
        setup.apply();
        // A refresh that still reads the old value changes neither the model nor what is sent.
        setup.session.read(Ok(defaults(50)));
        setup.write(2).await;
        setup.apply();
        setup.session.read(Ok(defaults(70)));
        setup.settle().await;
        assert_eq!(setup.sent(), volumes(&[60, 70]));
    });
}

#[test]
fn test_a_step_behind_a_set_is_added_to_it() {
    block_on(async {
        let setup = Setup::connected(defaults(50)).await;
        setup.ask(AudioChange::SetVolume(70));
        setup.write(1).await;
        setup.ask(AudioChange::SetVolume(80));
        setup.ask(step());
        setup.apply();
        setup.session.read(Ok(defaults(70)));
        assert_eq!(setup.write(2).await, Setting::Volume(85));
    });
}

#[test]
fn test_two_toggles_behind_a_mute_send_nothing_more() {
    block_on(async {
        let setup = Setup::connected(defaults(50)).await;
        setup.ask(AudioChange::ToggleMute);
        setup.write(1).await;
        setup.ask(AudioChange::ToggleMute);
        setup.ask(AudioChange::ToggleMute);
        setup.apply();
        setup.session.read(Ok(defaults(50)));
        setup.settle().await;
        assert_eq!(setup.sent(), [Setting::Mute(Mute::Muted)]);
    });
}

#[test]
fn test_a_toggle_behind_a_volume_is_sent_after_it() {
    block_on(async {
        let setup = Setup::connected(defaults(50)).await;
        setup.ask(AudioChange::SetVolume(60));
        setup.write(1).await;
        setup.ask(AudioChange::ToggleMute);
        setup.settle().await;
        assert_eq!(setup.sent(), volumes(&[60]));
        setup.apply();
        setup.session.read(Ok(defaults(60)));
        assert_eq!(setup.write(2).await, Setting::Mute(Mute::Muted));
    });
}

#[test]
fn test_a_changed_default_device_discards_the_unsent_request() {
    block_on(async {
        let setup = Setup::connected(defaults(90)).await;
        setup.ask(AudioChange::SetVolume(40));
        setup.write(1).await;
        setup.ask(AudioChange::SetVolume(95));
        setup.settle().await;
        setup.apply();
        let other = AudioDevice::new(("other".into(), "Other".into()), 20, Mute::Unmuted);
        setup.session.read(Ok((Some(other), None)));
        setup.settle().await;
        assert_eq!(setup.sent(), volumes(&[40]));
    });
}

#[test]
fn test_a_refused_write_keeps_the_connection_and_reads_again() {
    block_on(async {
        let setup = Setup::connected(defaults(50)).await;
        setup.ask(AudioChange::SetVolume(60));
        setup.write(1).await;
        setup.session.answer(Ok(Outcome::Refused));
        setup.session.read(Ok(defaults(30)));
        let state = setup.hub.audio_rx();
        until(|| state.borrow().sink().map(AudioDevice::volume) == Some(30)).await;
        setup.ask(step());
        assert_eq!(setup.write(2).await, Setting::Volume(35));
        assert_eq!(setup.server.connects().len(), 1);
    });
}

#[test]
fn test_volume_changes_on_a_muted_device_send_no_mute() {
    block_on(async {
        let muted = AudioDevice::new(("sink".into(), "Sink".into()), 50, Mute::Muted);
        let setup = Setup::connected((Some(muted.clone()), None)).await;
        setup.ask(AudioChange::SetVolume(60));
        setup.write(1).await;
        setup.apply();
        setup.session.read(Ok((Some(muted), None)));
        setup.ask(step());
        setup.write(2).await;
        assert_eq!(setup.sent(), volumes(&[60, 65]));
    });
}

/// Ends the session while one change is unsent and asks for another during the outage.
async fn lose_the_session(setup: &Setup) {
    setup.ask(AudioChange::SetVolume(60));
    setup.write(1).await;
    setup.ask(AudioChange::SetVolume(70));
    setup.session.answer(Err(lost()));
    let state = setup.hub.audio_rx();
    until(|| *state.borrow() == AudioState::default()).await;
    setup.ask(AudioChange::SetVolume(10));
}

/// Gives the new session its first read and checks that nothing was sent to it.
async fn read_again(setup: &Setup, session: &FakeSessionHandle) {
    session.read(Ok(defaults(30)));
    let state = setup.hub.audio_rx();
    until(|| state.borrow().sink().is_some()).await;
    setup.settle().await;
    assert_eq!(session.writes(), Vec::new(), "nothing is replayed");
}

/// Reconnects after an outage, asking once more before the first read, and returns the writes
/// of the new session after one step.
async fn writes_after_an_outage() -> Vec<Setting> {
    let setup = Setup::connected(defaults(50)).await;
    let second = setup.server.accept(Vec::new());
    lose_the_session(&setup).await;
    until(|| setup.server.connects().len() == 2).await;
    setup.ask(AudioChange::ToggleMute);
    setup.settle().await;
    read_again(&setup, &second).await;
    setup.ask(step());
    until(|| !second.writes().is_empty()).await;
    second.writes().into_iter().map(Write::setting).collect()
}

#[test]
fn test_nothing_is_replayed_after_a_reconnect() {
    block_on(async {
        assert_eq!(writes_after_an_outage().await, volumes(&[35]));
    });
}

#[test]
fn test_a_request_after_a_refused_address_is_not_kept_for_a_later_service() {
    block_on(async {
        let hub = SignalHub::new(Config::default());
        let server = FakeAudio::default();
        server.refuse(AudioError::RefusedAddress);
        let service = AudioService::new(Box::new(server), &hub);
        service.run(hub.audio_requests()).await;
        let change = AudioChange::ToggleMute;
        hub.request_audio(AudioRequest::new(AudioTarget::Sink, change));
        let mut later = hub.audio_requests().borrow().await;
        let wait = std::time::Duration::from_millis(20);
        let request = tokio::time::timeout(wait, later.recv()).await;
        drop(later);
        assert!(request.is_err(), "{request:?} was kept");
    });
}
