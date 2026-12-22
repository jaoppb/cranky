//! Changing devices on the fake server, and the whole service over its socket.
use std::sync::Arc;

use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::state::audio::{AudioChange, AudioDevice, AudioRequest, AudioTarget, Mute};
use cranky_test_utils::block_on;
use pulseaudio::protocol::{Command, Volume};
use tokio::task::JoinHandle;

use super::Setup;
use crate::adapters::AudioService;
use crate::domain::model::{Setting, Write};
use crate::ports::{AudioError, AudioSession, Outcome};
use crate::test_support::Behaviour;

const EVERY_WRITE: [(AudioTarget, Setting); 4] = [
    (AudioTarget::Sink, Setting::Volume(70)),
    (AudioTarget::Sink, Setting::Mute(Mute::Unmuted)),
    (AudioTarget::Source, Setting::Volume(20)),
    (AudioTarget::Source, Setting::Mute(Mute::Muted)),
];

async fn read_session(setup: &Setup) -> Box<dyn AudioSession> {
    let mut session = setup.session().await;
    session.defaults().await.unwrap();
    session
}

fn sink_write(percent: u32) -> Write {
    Write::new(AudioTarget::Sink, Setting::Volume(percent))
}

#[test]
fn test_each_write_reaches_its_device() {
    block_on(async {
        let setup = Setup::new("audio-writes");
        let mut session = read_session(&setup).await;
        for (target, setting) in EVERY_WRITE {
            let write = Write::new(target, setting);
            assert_eq!(session.set(write).await.unwrap(), Outcome::Applied);
        }
        let (sink, source) = session.defaults().await.unwrap();
        let read = [sink.unwrap(), source.unwrap()].map(|device| (device.volume(), device.muted()));
        assert_eq!(read, [(70, Mute::Unmuted), (20, Mute::Muted)]);
    });
}

#[test]
fn test_a_volume_is_set_on_every_channel_by_the_server_name() {
    block_on(async {
        let setup = Setup::new("audio-channels");
        let mut session = read_session(&setup).await;
        session.set(sink_write(50)).await.unwrap();
        let writes = setup.fake.writes();
        let [Command::SetSinkVolume(params)] = writes.as_slice() else {
            panic!("{writes:?}");
        };
        assert_eq!(params.device_name.as_deref(), Some(c"fake-sink"));
        let channels = params.volume.channels().iter().map(Volume::as_u32);
        assert_eq!(channels.collect::<Vec<_>>(), [0x8000, 0x8000]);
    });
}

#[test]
fn test_a_refused_write_leaves_the_session_working() {
    block_on(async {
        let setup = Setup::new("audio-refused");
        let mut session = read_session(&setup).await;
        setup.fake.behave(Behaviour::RefusesWrites);
        let outcome = session.set(sink_write(10)).await.unwrap();
        assert_eq!(outcome, Outcome::Refused);
        assert!(session.defaults().await.is_ok());
    });
}

#[test]
fn test_a_write_never_answered_times_out() {
    block_on(async {
        let setup = Setup::new("audio-silent-write");
        let mut session = read_session(&setup).await;
        setup.fake.behave(Behaviour::IgnoresWrites);
        let error = session.set(sink_write(10)).await.unwrap_err();
        assert!(matches!(error, AudioError::Timeout), "{error}");
    });
}

/// The service over the fake server's socket, once it has read the devices.
async fn service(setup: &Setup) -> (Arc<SignalHub>, JoinHandle<()>) {
    let hub = Arc::new(SignalHub::new(Config::default()));
    let server = setup.server(&setup.environment());
    let service = AudioService::new(Box::new(server), &hub);
    let task = tokio::spawn(service.run(hub.audio_requests()));
    wait_for_volume(&hub, 50).await;
    (hub, task)
}

async fn wait_for_volume(hub: &SignalHub, wanted: u32) {
    let mut state = hub.audio_rx();
    let volume = |device: Option<&AudioDevice>| device.map(AudioDevice::volume);
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        state.wait_for(|state| volume(state.sink()) == Some(wanted)),
    )
    .await
    .expect("the volume in time")
    .expect("the hub is alive");
}

fn set_sink(hub: &SignalHub, percent: i64) {
    let change = AudioChange::SetVolume(percent);
    hub.request_audio(AudioRequest::new(AudioTarget::Sink, change));
}

#[test]
fn test_a_request_is_applied_and_the_new_state_published() {
    block_on(async {
        let setup = Setup::new("audio-apply");
        let (hub, task) = service(&setup).await;
        set_sink(&hub, 30);
        wait_for_volume(&hub, 30).await;
        task.abort();
    });
}

#[test]
fn test_a_write_never_answered_reconnects() {
    block_on(async {
        let setup = Setup::new("audio-write-timeout");
        let (hub, task) = service(&setup).await;
        setup.fake.behave(Behaviour::IgnoresWrites);
        set_sink(&hub, 30);
        while setup.fake.clients() < 2 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        task.abort();
    });
}
