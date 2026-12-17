//! The MPRIS control (`crates/features/mpris/`) against a fake player on the private bus.

use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure_eq, within};
use cranky_dbus::adapters::connection::ZbusConnectionAdapter;
use cranky_events::state::mpris::{MprisCommand, MprisControl, PlayerName};
use cranky_mpris::adapters::zbus::control::send;
use std::sync::{Arc, Mutex};

pub(crate) fn cases() -> Vec<Case> {
    vec![case!(mpris::play_pause_reaches_the_player)]
}

/// A media player that records the methods it is asked to run.
struct FakePlayer {
    received: Arc<Mutex<Vec<&'static str>>>,
}

impl FakePlayer {
    /// Notes that `method` arrived.
    fn note(&self, method: &'static str) {
        if let Ok(mut received) = self.received.lock() {
            received.push(method);
        }
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl FakePlayer {
    fn play_pause(&self) {
        self.note("PlayPause");
    }

    fn next(&self) {
        self.note("Next");
    }
}

/// What the fake received so far.
fn received(log: &Arc<Mutex<Vec<&'static str>>>) -> Vec<&'static str> {
    log.lock().map_or_default(|received| received.clone())
}

async fn play_pause_reaches_the_player() -> Outcome {
    let log = Arc::new(Mutex::new(Vec::new()));
    let player = FakePlayer {
        received: Arc::clone(&log),
    };
    let _service = zbus::connection::Builder::session()
        .name("org.mpris.MediaPlayer2.crankytest")
        .serve_at("/org/mpris/MediaPlayer2", player)
        .build()
        .await
        .context("mpris: serve the fake player")?;
    let connection = ZbusConnectionAdapter::new().connect().await;
    let control = MprisControl::new(PlayerName::new("crankytest"), MprisCommand::PlayPause);

    within("the control", send(&connection, &control))
        .await?
        .context("send the control")?;

    ensure_eq("what the player got", &received(&log), &vec!["PlayPause"])
}
