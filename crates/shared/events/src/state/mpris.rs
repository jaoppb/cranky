//! Player and track value types, the `MprisState` snapshot published to modules, and the controls
//! a script sends to a player.
use serde::{Deserialize, Serialize};

/// The name of a media player on the bus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerName(String);
impl PlayerName {
    /// Wraps a player name as reported.
    #[must_use]
    pub fn new(val: impl Into<String>) -> Self {
        Self(val.into())
    }
    /// The player name as reported.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The title of the track a player is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackName(String);
impl TrackName {
    /// Wraps a track title as reported.
    #[must_use]
    pub fn new(val: impl Into<String>) -> Self {
        Self(val.into())
    }
}

/// The artist of the track a player is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackArtist(String);
impl TrackArtist {
    /// Wraps an artist as reported.
    #[must_use]
    pub fn new(val: impl Into<String>) -> Self {
        Self(val.into())
    }
}

/// The address of the album art of the track a player is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumArtUrl(String);
impl AlbumArtUrl {
    /// Wraps an album art address as reported.
    #[must_use]
    pub fn new(val: impl Into<String>) -> Self {
        Self(val.into())
    }
}

/// What a media player is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackStatus {
    /// It is playing a track.
    Playing,
    /// A track is paused.
    Paused,
    /// Nothing is playing and the player is stopped.
    Stopped,
    /// The player has not reported its status.
    Unknown,
}

/// One media player with its status and the track it is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerState {
    name: PlayerName,
    status: PlaybackStatus,
    track_name: Option<TrackName>,
    artist: Option<TrackArtist>,
    album_art: Option<AlbumArtUrl>,
}

impl PlayerState {
    /// A player called `name` that has not reported anything yet.
    #[must_use]
    pub const fn new(name: PlayerName) -> Self {
        Self {
            name,
            status: PlaybackStatus::Unknown,
            track_name: None,
            artist: None,
            album_art: None,
        }
    }

    /// Records what the player is doing.
    pub const fn set_status(&mut self, status: PlaybackStatus) {
        self.status = status;
    }
    /// Records the title of the track the player is on.
    pub fn set_track_name(&mut self, track_name: Option<TrackName>) {
        self.track_name = track_name;
    }
    /// Records the artist of the track the player is on.
    pub fn set_artist(&mut self, artist: Option<TrackArtist>) {
        self.artist = artist;
    }
    /// Records the album art of the track the player is on.
    pub fn set_album_art(&mut self, album_art: Option<AlbumArtUrl>) {
        self.album_art = album_art;
    }
}

/// Every media player on the bus and which one is active, as the hub publishes them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MprisState {
    active_player: Option<PlayerName>,
    // The key is a `String` because serde needs one to deserialize the map.
    players: std::collections::HashMap<String, PlayerState>,
}

impl MprisState {
    /// The state with `players` on the bus and `active_player` the one that counts.
    #[must_use]
    pub const fn new(
        active_player: Option<PlayerName>,
        players: std::collections::HashMap<String, PlayerState>,
    ) -> Self {
        Self {
            active_player,
            players,
        }
    }

    /// The player scripts show by default, if there is one.
    #[must_use]
    pub const fn active_player(&self) -> Option<&PlayerName> {
        self.active_player.as_ref()
    }

    /// Makes `player` the one scripts show by default; `None` leaves none.
    pub fn set_active_player(&mut self, player: Option<PlayerName>) {
        self.active_player = player;
    }

    /// Every player on the bus by its name.
    #[must_use]
    pub const fn players(&self) -> &std::collections::HashMap<String, PlayerState> {
        &self.players
    }

    /// Records `state` as the state of the player called `name`, replacing what was known.
    pub fn insert_player(&mut self, name: String, state: PlayerState) {
        self.players.insert(name, state);
    }

    /// Forgets the player called `name`.
    pub fn remove_player(&mut self, name: &str) {
        self.players.remove(name);
    }
}

/// What a script asks a media player to do, one method of `org.mpris.MediaPlayer2.Player` without
/// arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MprisCommand {
    /// Plays a paused player and pauses a playing one.
    PlayPause,
    /// Skips to the next track.
    Next,
    /// Goes back to the previous track.
    Previous,
    /// Starts playing.
    Play,
    /// Pauses playback.
    Pause,
    /// Stops playback.
    Stop,
}

/// A control sent to one media player, as `ui.action.mpris` builds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MprisControl {
    player: PlayerName,
    command: MprisCommand,
}

impl MprisControl {
    /// The control asking `player` to run `command`.
    #[must_use]
    pub const fn new(player: PlayerName, command: MprisCommand) -> Self {
        Self { player, command }
    }

    /// The player it is for: the bus name without its `org.mpris.MediaPlayer2.` prefix.
    #[must_use]
    pub const fn player(&self) -> &PlayerName {
        &self.player
    }

    /// What the player is asked to do.
    #[must_use]
    pub const fn command(&self) -> MprisCommand {
        self.command
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_control_serializes_to_the_form_scripts_build() {
        let control = MprisControl::new(PlayerName::new("spotify"), MprisCommand::PlayPause);
        let json = serde_json::to_string(&control).unwrap();
        assert_eq!(json, r#"{"player":"spotify","command":"PlayPause"}"#);
        let back: MprisControl = serde_json::from_str(&json).unwrap();
        assert_eq!(back, control);
        assert_eq!(back.player().as_str(), "spotify");
        assert_eq!(back.command(), MprisCommand::PlayPause);
    }
}
