//! The MPRIS control (`crates/features/mpris/`) against a fake player on the private bus.

use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure_eq, within};
use cranky_dbus::adapters::connection::ZbusConnectionAdapter;
use cranky_events::state::mpris::{
    Ability, MprisCommand, MprisControl, MprisNumber, PlayerName, PlayerState, TrackId,
};
use cranky_mpris::adapters::zbus::control::send;
use std::sync::{Arc, Mutex};

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(mpris::play_pause_reaches_the_player),
        case!(mpris::seek_and_volume_reach_the_player),
    ]
}

/// A media player that records the methods it is asked to run.
struct FakePlayer {
    received: Arc<Mutex<Vec<String>>>,
    volume: Arc<Mutex<f64>>,
}

impl FakePlayer {
    /// Notes that `method` arrived.
    fn note(&self, method: String) {
        if let Ok(mut received) = self.received.lock() {
            received.push(method);
        }
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl FakePlayer {
    fn play_pause(&self) {
        self.note("PlayPause".to_string());
    }

    fn next(&self) {
        self.note("Next".to_string());
    }

    fn seek(&self, offset: i64) {
        self.note(format!("Seek {offset}"));
    }

    fn set_position(&self, track: zbus::OwnedObjectPath, position: i64) {
        self.note(format!("SetPosition {} {position}", track.into_inner()));
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.volume.lock().map_or(0.0, |volume| *volume)
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        if let Ok(mut current) = self.volume.lock() {
            *current = volume;
        }
        self.note(format!("Volume {volume}"));
    }
}

/// What the fake received so far.
fn received(log: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    log.lock().map_or_default(|received| received.clone())
}

async fn play_pause_reaches_the_player() -> Outcome {
    let log = Arc::new(Mutex::new(Vec::new()));
    let player = FakePlayer {
        received: Arc::clone(&log),
        volume: Arc::default(),
    };
    let _service = zbus::connection::Builder::session()
        .name("org.mpris.MediaPlayer2.crankytest")
        .serve_at("/org/mpris/MediaPlayer2", player)
        .build()
        .await
        .context("mpris: serve the fake player")?;
    let connection = ZbusConnectionAdapter::new().connect().await;
    let control = MprisControl::new(PlayerName::new("crankytest"), MprisCommand::PlayPause);

    within("the control", send(&connection, &control, None))
        .await?
        .context("send the control")?;

    ensure_eq(
        "what the player got",
        &received(&log),
        &vec!["PlayPause".to_string()],
    )
}

/// A `crankytest` the hub would publish: it can seek and be controlled, on track `/track/1`.
fn published_player() -> PlayerState {
    let mut player = PlayerState::new(PlayerName::new("crankytest"));
    player.set_can_seek(Ability::Able);
    player.set_can_control(Ability::Able);
    player.set_volume(Some(MprisNumber::new(0.5)));
    player.set_length(Some(MprisNumber::new(300.0)));
    player.set_track_id(Some(TrackId::new("/track/1")));
    player
}

/// Serves a fake player on the bus as `crankytest`, at volume 0.5, recording into `log`.
async fn serve_fake(log: &Arc<Mutex<Vec<String>>>) -> Outcome<zbus::Connection> {
    let player = FakePlayer {
        received: Arc::clone(log),
        volume: Arc::new(Mutex::new(0.5)),
    };
    zbus::connection::Builder::session()
        .name("org.mpris.MediaPlayer2.crankytest")
        .serve_at("/org/mpris/MediaPlayer2", player)
        .build()
        .await
        .context("mpris: serve the fake player")
}

async fn seek_and_volume_reach_the_player() -> Outcome {
    let log = Arc::new(Mutex::new(Vec::new()));
    let _service = serve_fake(&log).await?;
    let connection = ZbusConnectionAdapter::new().connect().await;
    let state = published_player();
    let commands = [
        MprisCommand::Seek(MprisNumber::new(-10.5)),
        MprisCommand::SetPosition(MprisNumber::new(75.0)),
        MprisCommand::SetVolume(MprisNumber::new(0.25)),
    ];
    for command in commands {
        let control = MprisControl::new(PlayerName::new("crankytest"), command);
        within("the control", send(&connection, &control, Some(&state)))
            .await?
            .context("send the control")?;
    }

    let expected = vec![
        "Seek -10500000".to_string(),
        "SetPosition /track/1 75000000".to_string(),
        "Volume 0.25".to_string(),
    ];
    ensure_eq("what the player got", &received(&log), &expected)
}
