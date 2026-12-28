//! The MPRIS adapter (`crates/features/mpris/`) against fake players on the private bus: the
//! controls, and which player is the active one.

use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure_eq, within};
use cranky_config::domain::Config;
use cranky_dbus::adapters::connection::ZbusConnectionAdapter;
use cranky_events::signals::{PositionWatch, SignalHub};
use cranky_events::state::mpris::{
    Ability, MprisCommand, MprisControl, MprisNumber, PlayerName, PlayerState, TrackId,
};
use cranky_mpris::adapters::zbus::ZbusMprisAdapter;
use cranky_mpris::adapters::zbus::control::send;
use cranky_primitives::ModuleId;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(mpris::play_pause_reaches_the_player),
        case!(mpris::seek_and_volume_reach_the_player),
        case!(mpris::the_playing_player_is_the_active_one),
        case!(mpris::a_seeked_signal_moves_the_position),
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

/// A media player that only says what it is doing.
struct StatusPlayer {
    status: &'static str,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl StatusPlayer {
    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.status.to_string()
    }
}

/// Serves a player in `status` on a connection of its own, as `name`.
async fn serve_status(name: &str, status: &'static str) -> Outcome<zbus::Connection> {
    zbus::connection::Builder::session()
        .name(format!("org.mpris.MediaPlayer2.{name}"))
        .serve_at("/org/mpris/MediaPlayer2", StatusPlayer { status })
        .build()
        .await
        .context("mpris: serve a player with a status")
}

/// Has `service` report `status` from now on.
async fn report(service: &zbus::Connection, status: &'static str) -> Outcome {
    let player = service
        .object_server()
        .interface::<_, StatusPlayer>("/org/mpris/MediaPlayer2")
        .await
        .context("mpris: find the served player")?;
    let mut served = player.get_mut().await;
    served.status = status;
    served
        .playback_status_changed(player.signal_emitter())
        .await
        .context("mpris: announce the status")
}

/// Waits until `name` is the active player of `hub`.
async fn becomes_active(hub: &SignalHub, name: &str) -> Outcome {
    let mut state = hub.mpris_rx();
    let wanted = Some(PlayerName::new(name));
    let active = state.wait_for(|state| state.active_player() == wanted.as_ref());
    within(&format!("{name} becoming active"), active)
        .await?
        .map(drop)
        .context("the MPRIS channel closed")
}

async fn the_playing_player_is_the_active_one() -> Outcome {
    let idle = serve_status("crankyidle", "Stopped").await?;
    let busy = serve_status("crankybusy", "Playing").await?;
    let hub = SignalHub::new(Config::default());
    let connection = Arc::new(ZbusConnectionAdapter::new().connect().await);
    let adapter = ZbusMprisAdapter::new(connection, &hub);
    within("the watcher", adapter.start_watching())
        .await?
        .context("start the watcher")?;
    becomes_active(&hub, "crankybusy").await?;

    within(
        "the change of status moving the active player",
        swap(&hub, &idle, &busy),
    )
    .await?
}

/// Has `idle` start playing and `busy` pause until the hub makes `crankyidle` active, saying so
/// again each time: the adapter may still be subscribing to their changes.
async fn swap(hub: &SignalHub, idle: &zbus::Connection, busy: &zbus::Connection) -> Outcome {
    let wanted = Some(PlayerName::new("crankyidle"));
    while hub.mpris_rx().borrow().active_player() != wanted.as_ref() {
        report(idle, "Playing").await?;
        report(busy, "Paused").await?;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

/// A media player that stays at one position until it says it moved.
struct SeekingPlayer {
    micros: i64,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl SeekingPlayer {
    #[zbus(property)]
    const fn position(&self) -> i64 {
        self.micros
    }

    #[zbus(signal)]
    async fn seeked(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        micros: i64,
    ) -> zbus::Result<()>;
}

/// Whether the published position of `name` is `seconds`.
fn is_at(hub: &SignalHub, name: &str, seconds: f64) -> bool {
    let position = hub
        .mpris_rx()
        .borrow()
        .players()
        .get(name)
        .and_then(PlayerState::position);
    position.is_some_and(|position| position == MprisNumber::new(seconds))
}

async fn a_seeked_signal_moves_the_position() -> Outcome {
    let service = zbus::connection::Builder::session()
        .name("org.mpris.MediaPlayer2.crankyseek")
        .serve_at(
            "/org/mpris/MediaPlayer2",
            SeekingPlayer { micros: 10_000_000 },
        )
        .build()
        .await
        .context("mpris: serve a seeking player")?;
    let hub = SignalHub::new(Config::default());
    let connection = Arc::new(ZbusConnectionAdapter::new().connect().await);
    let adapter = ZbusMprisAdapter::new(connection, &hub);
    within("the watcher", adapter.start_watching())
        .await?
        .context("start the watcher")?;
    hub.watch_positions(ModuleId::new(1), PositionWatch::Start);

    within("the seek", announce_until_moved(&hub, &service)).await?
}

/// Emits `Seeked` to 90 s until the hub shows it, between two polls of the 10 s the player
/// reports: the adapter may still be subscribing.
async fn announce_until_moved(hub: &SignalHub, service: &zbus::Connection) -> Outcome {
    let player = service
        .object_server()
        .interface::<_, SeekingPlayer>("/org/mpris/MediaPlayer2")
        .await
        .context("mpris: find the seeking player")?;
    while !is_at(hub, "crankyseek", 90.0) {
        if is_at(hub, "crankyseek", 10.0) {
            SeekingPlayer::seeked(player.signal_emitter(), 90_000_000)
                .await
                .context("mpris: announce the seek")?;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}
