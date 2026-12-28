//! What a control shows before its player reports it, and when the player's word takes over.
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;

use super::fake_bus::{Change, FakeBus, Seek, metadata, mpris_name, props, reaches, text};
use crate::adapters::zbus::{MprisRequests, ZbusMprisAdapter};
use cranky_config::domain::Config;
use cranky_dbus::domain::{DBusValue, Destination, Interface, Member, Path, PropertiesMap};
use cranky_dbus::ports::DbusConnectionPort;
use cranky_events::signals::{PositionWatch, SignalHub};
use cranky_events::state::mpris::{
    MprisCommand, MprisControl, MprisNumber, MprisState, PlayerName, PlayerState,
};
use cranky_primitives::ModuleId;
use cranky_test_utils::block_on;

const EVERY: Duration = Duration::from_millis(10);
/// Long enough for many rounds of the poll.
const A_WHILE: Duration = Duration::from_millis(100);

/// `vlc` paused at 10 s of a 200 s track with volume 0.5, watched and polled every 10 ms.
struct Player {
    bus: Arc<FakeBus>,
    hub: SignalHub,
    requests: MprisRequests,
    changes: mpsc::UnboundedSender<Change>,
    seeks: mpsc::UnboundedSender<Seek>,
}

fn track(id: &str) -> DBusValue {
    metadata(vec![
        ("mpris:trackid", text(id)),
        ("mpris:length", DBusValue::Int(200_000_000)),
    ])
}

/// A bus with `vlc`, and the senders of the signals it makes.
fn bus() -> (
    Arc<FakeBus>,
    mpsc::UnboundedSender<Change>,
    mpsc::UnboundedSender<Seek>,
) {
    let mut bus = FakeBus {
        names: Some(vec![Destination::new(mpris_name("vlc"))]),
        ..FakeBus::default()
    };
    let changes = bus.with_player(&mpris_name("vlc"), paused_at_ten());
    let seeks = bus.with_seeks(&mpris_name("vlc"));
    let _names = bus.with_name_changes();
    (Arc::new(bus), changes, seeks)
}

fn paused_at_ten() -> PropertiesMap {
    props(vec![
        ("Position", DBusValue::Int(10_000_000)),
        ("Volume", DBusValue::Float(0.5)),
        ("CanSeek", DBusValue::Bool(true)),
        ("CanControl", DBusValue::Bool(true)),
        ("Metadata", track("/track/1")),
    ])
}

async fn player() -> Player {
    let (bus, changes, seeks) = bus();
    let conn: Arc<dyn DbusConnectionPort> = bus.clone();
    let hub = SignalHub::new(Config::default());
    let requests = MprisRequests::new(hub.mpris_tx());
    let adapter = ZbusMprisAdapter::new(conn, &hub).with_requests(requests.clone());
    adapter.start_watching().await.unwrap();
    adapter.spawn_position_poll(EVERY);
    hub.watch_positions(ModuleId::new(1), PositionWatch::Start);
    let player = Player {
        bus,
        hub,
        requests,
        changes,
        seeks,
    };
    player.shows(position_is(10.0)).await;
    player
}

impl Player {
    async fn shows(&self, wanted: impl Fn(&MprisState) -> bool + Sync) {
        let mut state = self.hub.mpris_rx();
        assert!(
            reaches(&mut state, wanted).await,
            "{:?}",
            self.hub.mpris_rx().borrow()
        );
    }

    fn position(&self) -> f64 {
        let state = self.hub.mpris_rx();
        let state = state.borrow();
        state.players()["vlc"].position().unwrap().value()
    }

    fn moves_to(&self, seconds: i64) {
        let moved = props(vec![(
            "Position",
            DBusValue::Int(seconds.saturating_mul(1_000_000)),
        )]);
        let mut players = self.bus.moved.lock().unwrap();
        players.insert(mpris_name("vlc"), moved);
    }

    fn says(&self, changed: Vec<(&str, DBusValue)>) {
        let interface = Interface::new("org.mpris.MediaPlayer2.Player");
        self.changes.send((interface, props(changed))).unwrap();
    }
}

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

fn position_is(seconds: f64) -> impl Fn(&MprisState) -> bool + Sync {
    move |state| {
        let player = state.players().get("vlc");
        let position = player.and_then(PlayerState::position);
        position.is_some_and(|position| close(position.value(), seconds))
    }
}

fn volume_is(volume: f64) -> impl Fn(&MprisState) -> bool + Sync {
    move |state| {
        let player = state.players().get("vlc");
        let shown = player.and_then(PlayerState::volume);
        shown.is_some_and(|shown| close(shown.value(), volume))
    }
}

fn control(command: fn(MprisNumber) -> MprisCommand, value: f64) -> MprisControl {
    let command = command(MprisNumber::new(value));
    MprisControl::new(PlayerName::new("vlc"), command)
}

#[test]
fn a_seek_shows_at_once_over_old_polls_until_the_player_gets_there() {
    block_on(async {
        let player = player().await;
        let seek = control(MprisCommand::SetPosition, 100.0);
        assert!(player.requests.publish(&seek).is_some());
        assert!(close(player.position(), 100.0), "shown before any reply");
        tokio::time::sleep(A_WHILE).await;
        assert!(close(player.position(), 100.0), "old polls do not win");
        player.moves_to(101);
        player.shows(position_is(101.0)).await;
        player.moves_to(103);
        player.shows(position_is(103.0)).await;
    });
}

#[test]
fn a_seek_the_player_ignores_ends_on_its_report_after_two_seconds() {
    block_on(async {
        let player = player().await;
        let asked = tokio::time::Instant::now();
        let _request = player.requests.publish(&control(MprisCommand::Seek, 30.0));
        assert!(close(player.position(), 40.0));
        player.shows(position_is(10.0)).await;
        assert!(
            asked.elapsed() >= Duration::from_secs(2),
            "{:?}",
            asked.elapsed()
        );
    });
}

#[test]
fn relative_seeks_add_up_and_stay_in_the_track() {
    block_on(async {
        let player = player().await;
        for _ in 0..3 {
            let _request = player.requests.publish(&control(MprisCommand::Seek, 10.0));
        }
        assert!(close(player.position(), 40.0));
        let _request = player.requests.publish(&control(MprisCommand::Seek, 500.0));
        assert!(close(player.position(), 200.0));
        let _request = player
            .requests
            .publish(&control(MprisCommand::Seek, -500.0));
        assert!(close(player.position(), 0.0));
    });
}

#[test]
fn a_failed_call_brings_the_reported_value_back_unless_a_later_one_replaced_it() {
    block_on(async {
        let player = player().await;
        let first = player.requests.publish(&control(MprisCommand::Seek, 10.0));
        let second = player.requests.publish(&control(MprisCommand::Seek, 10.0));
        first.unwrap().revert();
        assert!(close(player.position(), 30.0));
        second.unwrap().revert();
        assert!(close(player.position(), 10.0));
    });
}

#[test]
fn a_control_the_player_cannot_do_shows_nothing() {
    block_on(async {
        let player = player().await;
        let past_the_end = control(MprisCommand::SetPosition, 500.0);
        assert!(player.requests.publish(&past_the_end).is_none());
        let next = MprisControl::new(PlayerName::new("vlc"), MprisCommand::Next);
        assert!(player.requests.publish(&next).is_none());
        assert!(close(player.position(), 10.0));
    });
}

#[test]
fn seeked_moves_the_position_and_ends_the_wait() {
    block_on(async {
        let player = player().await;
        let _request = player.requests.publish(&control(MprisCommand::Seek, 90.0));
        player.moves_to(55);
        let seeked = (
            Path::new("/org/mpris/MediaPlayer2"),
            Member::new("Seeked"),
            DBusValue::Int(55_000_000),
        );
        player.seeks.send(seeked).unwrap();
        player.shows(position_is(55.0)).await;
        tokio::time::sleep(A_WHILE).await;
        assert!(close(player.position(), 55.0));
    });
}

#[test]
fn another_track_ends_the_wait_for_a_position() {
    block_on(async {
        let player = player().await;
        let _request = player.requests.publish(&control(MprisCommand::Seek, 90.0));
        player.says(vec![("Metadata", track("/track/2"))]);
        player.shows(position_is(10.0)).await;
    });
}

#[test]
fn a_volume_shows_at_once_and_waits_for_the_player_to_report_it() {
    block_on(async {
        let player = player().await;
        let _request = player
            .requests
            .publish(&control(MprisCommand::SetVolume, 0.8));
        assert!(volume_is(0.8)(&player.hub.mpris_rx().borrow()));
        player.says(vec![("Volume", DBusValue::Float(0.6))]);
        tokio::time::sleep(A_WHILE).await;
        assert!(volume_is(0.8)(&player.hub.mpris_rx().borrow()));
        player.says(vec![("Volume", DBusValue::Float(0.8))]);
        player.says(vec![("Volume", DBusValue::Float(0.3))]);
        player.shows(volume_is(0.3)).await;
    });
}

#[test]
fn a_volume_step_the_player_ignores_ends_on_its_volume() {
    block_on(async {
        let player = player().await;
        for _ in 0..2 {
            let _request = player
                .requests
                .publish(&control(MprisCommand::StepVolume, 0.05));
        }
        assert!(volume_is(0.6)(&player.hub.mpris_rx().borrow()));
        player.shows(volume_is(0.5)).await;
    });
}
