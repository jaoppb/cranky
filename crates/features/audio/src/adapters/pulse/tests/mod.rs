use std::path::PathBuf;
use std::time::{Duration, Instant};

use cranky_config::domain::Config;
use cranky_env::domain::{HomeDir, PulseEnvironment};
use cranky_events::signals::SignalHub;
use cranky_events::state::audio::{AudioDevice, Availability, Mute};
use cranky_test_utils::{TestHome, block_on};

use super::{HANDSHAKE_TIMEOUT, PulseServer};
use crate::adapters::AudioService;
use crate::ports::{AudioError, AudioServer, AudioSession, Defaults};
use crate::test_support::{Behaviour, FakePulse};

/// A fake server on the runtime socket of a home of its own.
struct Setup {
    home: TestHome,
    fake: FakePulse,
}

impl Setup {
    fn new(label: &str) -> Self {
        let home = TestHome::new(label);
        std::fs::create_dir_all(home.path().join("pulse")).unwrap();
        let fake = FakePulse::start(&home.path().join("pulse/native")).unwrap();
        Self { home, fake }
    }

    fn environment(&self) -> PulseEnvironment {
        PulseEnvironment::resolve(None, &HomeDir::new(self.home.path().to_path_buf()))
    }

    fn server(&self, environment: &PulseEnvironment) -> PulseServer {
        PulseServer::new(environment, self.home.path())
    }

    async fn connect(&self) -> Result<Box<dyn AudioSession>, AudioError> {
        self.server(&self.environment()).connect().await
    }

    async fn session(&self) -> Box<dyn AudioSession> {
        self.connect().await.unwrap()
    }

    fn write_cookie(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.home.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

fn volume(device: Option<&AudioDevice>) -> Option<u32> {
    device.map(AudioDevice::volume)
}

async fn changed(session: &mut Box<dyn AudioSession>) -> Result<(), AudioError> {
    tokio::time::timeout(Duration::from_secs(5), session.changed())
        .await
        .expect("changed to resolve")
}

#[test]
fn test_the_first_read_gives_the_fake_devices() {
    block_on(async {
        let setup = Setup::new("audio-read");
        let (sink, source) = setup.session().await.defaults().await.unwrap();
        let sink = sink.unwrap();
        assert_eq!(sink.name(), "fake-sink");
        assert_eq!(sink.description(), "Fake Speakers");
        assert_eq!((sink.volume(), sink.muted()), (50, Mute::Muted));
        let source = source.unwrap();
        assert_eq!(source.name(), "fake-source");
        assert_eq!((source.volume(), source.muted()), (100, Mute::Unmuted));
    });
}

#[test]
fn test_an_announced_change_resolves_changed_and_the_next_read_sees_it() {
    block_on(async {
        let setup = Setup::new("audio-change");
        let mut session = setup.session().await;
        session.defaults().await.unwrap();
        setup.fake.set_sink_volume(70);
        setup.fake.announce();
        changed(&mut session).await.unwrap();
        let (sink, _) = session.defaults().await.unwrap();
        assert_eq!(volume(sink.as_ref()), Some(70));
    });
}

#[test]
fn test_many_events_before_one_wait_resolve_it_once() {
    block_on(async {
        let setup = Setup::new("audio-burst");
        let mut session = setup.session().await;
        for _ in 0..20 {
            setup.fake.announce();
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        changed(&mut session).await.unwrap();
        let second = tokio::time::timeout(Duration::from_millis(200), session.changed()).await;
        assert!(second.is_err(), "a second wake");
    });
}

/// The error the first read ends with when the server behaves so.
async fn read_failure(behaviour: Behaviour) -> AudioError {
    let setup = Setup::new("audio-failure");
    setup.fake.behave(behaviour);
    let mut session = setup.session().await;
    session.defaults().await.unwrap_err()
}

#[test]
fn test_a_bad_frame_or_a_closed_socket_fails_the_session() {
    block_on(async {
        for behaviour in [
            Behaviour::OversizedFrame,
            Behaviour::MalformedFrame,
            Behaviour::Closes,
        ] {
            let setup = Setup::new("audio-bad");
            setup.fake.behave(behaviour);
            let mut session = setup.session().await;
            let error = session.defaults().await.unwrap_err();
            assert!(matches!(error, AudioError::Connection(_)), "{behaviour:?}");
            assert!(changed(&mut session).await.is_err(), "{behaviour:?}");
        }
    });
}

#[test]
fn test_a_request_never_answered_times_out() {
    let error = block_on(read_failure(Behaviour::SilentAfterHandshake));
    assert!(matches!(error, AudioError::Timeout), "{error}");
}

#[test]
fn test_a_handshake_never_answered_times_out() {
    block_on(async {
        let setup = Setup::new("audio-silent");
        setup.fake.behave(Behaviour::SilentHandshake);
        let since = Instant::now();
        let error = setup.connect().await.err().unwrap();
        assert!(matches!(error, AudioError::Timeout), "{error}");
        assert!(since.elapsed() >= HANDSHAKE_TIMEOUT);
    });
}

#[test]
fn test_a_refused_authentication_is_the_authentication_error() {
    block_on(async {
        let setup = Setup::new("audio-auth");
        setup.fake.behave(Behaviour::RefusesAuthentication);
        let error = setup.connect().await.err().unwrap();
        assert!(matches!(error, AudioError::Authentication), "{error}");
    });
}

/// The cookie the fake received from a client with `environment`.
async fn sent_cookie(setup: &Setup, environment: &PulseEnvironment) -> Vec<u8> {
    setup.server(environment).connect().await.unwrap();
    setup.fake.cookie()
}

#[test]
fn test_without_a_cookie_file_256_zero_bytes_are_sent() {
    block_on(async {
        let setup = Setup::new("audio-no-cookie");
        let sent = sent_cookie(&setup, &setup.environment()).await;
        assert_eq!(sent, [0; 256]);
    });
}

#[test]
fn test_the_cookie_in_the_home_directory_is_sent_and_a_wrong_size_skipped() {
    block_on(async {
        let setup = Setup::new("audio-cookie");
        setup.write_cookie(".config/pulse/cookie", &[1; 255]);
        setup.write_cookie(".pulse-cookie", &[2; 256]);
        let sent = sent_cookie(&setup, &setup.environment()).await;
        assert_eq!(sent, [2; 256]);
    });
}

#[test]
fn test_pulse_cookie_is_sent_instead_of_the_file() {
    block_on(async {
        let setup = Setup::new("audio-cookie-variable");
        setup.write_cookie(".pulse-cookie", &[2; 256]);
        let named = setup.write_cookie("named", &[3; 256]);
        let environment = setup.environment().with_cookie(Some(named));
        assert_eq!(sent_cookie(&setup, &environment).await, [3; 256]);
    });
}

/// The defaults of a fake that `arrange` set up.
async fn defaults_of(label: &str, arrange: fn(&FakePulse)) -> (Defaults, usize) {
    let setup = Setup::new(label);
    arrange(&setup.fake);
    let mut session = setup.session().await;
    let defaults = session.defaults().await.unwrap();
    session.defaults().await.expect("the session still works");
    (defaults, setup.fake.lookups())
}

#[test]
fn test_a_monitor_source_is_no_source() {
    let ((sink, source), _) = block_on(defaults_of(
        "audio-monitor",
        FakePulse::make_source_a_monitor,
    ));
    assert!(sink.is_some());
    assert_eq!(source, None);
}

#[test]
fn test_an_error_for_the_sink_lookup_gives_no_sink() {
    let ((sink, source), _) = block_on(defaults_of("audio-no-sink", |fake| {
        fake.behave(Behaviour::NoSinkEntity);
    }));
    assert_eq!(sink, None);
    assert!(source.is_some());
}

#[test]
fn test_empty_default_names_give_no_device_without_a_lookup() {
    let (defaults, lookups) = block_on(defaults_of("audio-empty", FakePulse::forget_defaults));
    assert_eq!(defaults, (None, None));
    assert_eq!(lookups, 0);
}

#[test]
fn test_a_remote_address_is_refused_without_connecting() {
    block_on(async {
        let setup = Setup::new("audio-remote");
        for server in ["tcp:localhost", "{machine-id}unix:/run/pulse/native"] {
            let environment = setup.environment().with_server(Some(server.into()));
            let error = setup.server(&environment).connect().await.err().unwrap();
            assert!(matches!(error, AudioError::RefusedAddress), "{server}");
        }
        assert_eq!(setup.fake.clients(), 0);
    });
}

#[test]
fn test_the_service_connects_once_a_server_appears() {
    block_on(async {
        let home = TestHome::new("audio-appears");
        std::fs::create_dir_all(home.path().join("pulse")).unwrap();
        let hub = SignalHub::new(Config::default());
        let server = PulseServer::new(&PulseEnvironment::empty(), home.path());
        let service = AudioService::new(Box::new(server), &hub);
        let task = tokio::spawn(service.run(hub.audio_requests()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut state = hub.audio_rx();
        assert_eq!(state.borrow().available(), Availability::Unavailable);

        let _fake = FakePulse::start(&home.path().join("pulse/native")).unwrap();
        let connected = state.wait_for(|state| state.available() == Availability::Available);
        tokio::time::timeout(Duration::from_secs(5), connected)
            .await
            .expect("a connection")
            .unwrap();
        task.abort();
    });
}

mod writes;
