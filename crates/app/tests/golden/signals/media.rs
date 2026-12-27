//! MPRIS players. The cover they point at is answered by the harness's image store.

use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::mpris::{
    Ability, ArtUrl, MprisNumber, MprisState, PlaybackStatus, PlayerName, PlayerState, TrackArtist,
    TrackName,
};

/// The address of the only cover.
pub(crate) const COVER: &str = "file:///golden/cover.png";

/// The bus name of the first player.
const FIRST: &str = "org.mpris.MediaPlayer2.tunes";

const LONG_TITLE: &str = "The Extremely Long Title of a Song That Never Seems to Reach Its End";
const LONG_ARTIST: &str = "An Orchestra With a Remarkably Long Name and Its Many Guest Soloists";

/// A playing player with a cover that can do everything, 75 s into a 3 minute 45 track.
fn player() -> PlayerState {
    let mut player = PlayerState::new(PlayerName::new("Tunes"));
    player.set_status(PlaybackStatus::Playing);
    player.set_track_name(Some(TrackName::new("Song")));
    player.set_artist(Some(TrackArtist::new("Band")));
    player.set_art_url(Some(ArtUrl::new(COVER)));
    player.set_volume(Some(MprisNumber::new(0.6)));
    player.set_position(Some(MprisNumber::new(75.0)));
    player.set_length(Some(MprisNumber::new(225.0)));
    player.set_can_seek(Ability::Able);
    player.set_can_control(Ability::Able);
    player.set_can_go_next(Ability::Able);
    player.set_can_go_previous(Ability::Able);
    player
}

fn publish(hub: &SignalHub, players: Vec<(&str, PlayerState)>) -> Vec<SignalKind> {
    let active = players.first().map(|(name, _)| PlayerName::new(*name));
    let players = players
        .into_iter()
        .map(|(name, state)| (name.to_owned(), state))
        .collect();
    hub.mpris_tx()
        .send_replace(MprisState::new(active, players));
    vec![SignalKind::Mpris]
}

fn one(hub: &SignalHub, state: PlayerState) -> Vec<SignalKind> {
    publish(hub, vec![(FIRST, state)])
}

pub(crate) fn playing(hub: &SignalHub) -> Vec<SignalKind> {
    one(hub, player())
}

pub(crate) fn no_players(hub: &SignalHub) -> Vec<SignalKind> {
    publish(hub, Vec::new())
}

fn long_track(length: f64) -> PlayerState {
    let mut state = player();
    state.set_track_name(Some(TrackName::new(LONG_TITLE)));
    state.set_artist(Some(TrackArtist::new(LONG_ARTIST)));
    state.set_length(Some(MprisNumber::new(length)));
    state
}

pub(crate) fn long_text(hub: &SignalHub) -> Vec<SignalKind> {
    one(hub, long_track(225.0))
}

/// Long title and artist, a track over an hour.
pub(crate) fn long_track_over_an_hour(hub: &SignalHub) -> Vec<SignalKind> {
    one(hub, long_track(3_725.0))
}

/// Paused, with no title and no artist.
pub(crate) fn paused_untitled(hub: &SignalHub) -> Vec<SignalKind> {
    let mut state = player();
    state.set_status(PlaybackStatus::Paused);
    state.set_track_name(None);
    state.set_artist(None);
    one(hub, state)
}

pub(crate) fn two_players(hub: &SignalHub) -> Vec<SignalKind> {
    let second = ("org.mpris.MediaPlayer2.videos", player());
    publish(hub, vec![(FIRST, player()), second])
}

pub(crate) fn no_cover(hub: &SignalHub) -> Vec<SignalKind> {
    let mut state = player();
    state.set_art_url(None);
    one(hub, state)
}

/// Cannot seek, set the volume or skip, and has no length.
pub(crate) fn uncontrollable(hub: &SignalHub) -> Vec<SignalKind> {
    let mut state = player();
    state.set_can_seek(Ability::Unable);
    state.set_can_control(Ability::Unable);
    state.set_length(None);
    state.set_volume(None);
    state.set_can_go_next(Ability::Unable);
    state.set_can_go_previous(Ability::Unable);
    one(hub, state)
}

pub(crate) fn no_seek(hub: &SignalHub) -> Vec<SignalKind> {
    let mut state = player();
    state.set_can_seek(Ability::Unable);
    one(hub, state)
}

/// Paused, with no previous or next track.
pub(crate) fn alone_and_paused(hub: &SignalHub) -> Vec<SignalKind> {
    let mut state = player();
    state.set_status(PlaybackStatus::Paused);
    state.set_can_go_next(Ability::Unable);
    state.set_can_go_previous(Ability::Unable);
    one(hub, state)
}

/// What the panel reads, and the readings its embedded metrics card shows.
pub(crate) fn full_panel(hub: &SignalHub) -> Vec<SignalKind> {
    let mut kinds = panel(hub);
    kinds.extend(super::metrics::card(hub));
    kinds.extend(super::notifications::one_listed(hub));
    kinds
}

/// The full panel, with a service that receives and has nothing listed.
pub(crate) fn full_panel_nothing_listed(hub: &SignalHub) -> Vec<SignalKind> {
    let mut kinds = panel(hub);
    kinds.extend(super::metrics::card(hub));
    kinds.extend(super::notifications::nothing_listed(hub));
    kinds
}

/// What the quick actions panel reads: a player, the audio devices and a backlight.
pub(crate) fn panel(hub: &SignalHub) -> Vec<SignalKind> {
    let mut kinds = playing(hub);
    kinds.extend(super::power::volume(hub));
    kinds.extend(super::power::backlight(hub));
    kinds
}

pub(crate) fn panel_muted(hub: &SignalHub) -> Vec<SignalKind> {
    let mut kinds = playing(hub);
    kinds.extend(super::power::muted(hub));
    kinds.extend(super::power::backlight(hub));
    kinds
}
