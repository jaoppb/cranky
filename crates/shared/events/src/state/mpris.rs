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

/// The identifier of the track a player is on, a D-Bus object path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackId(String);
impl TrackId {
    /// Wraps a track identifier as reported.
    #[must_use]
    pub fn new(val: impl Into<String>) -> Self {
        Self(val.into())
    }
    /// The track identifier as reported.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A number a script sends to a player: seconds or a volume, valid or not.
///
/// The adapter validates it against the player. Two numbers are equal when their bits are (so
/// `NaN` equals itself and `0.0` differs from `-0.0`), which lets the types holding it be `Eq`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MprisNumber(f64);
impl MprisNumber {
    /// Wraps `value` untouched.
    #[must_use]
    pub const fn new(value: f64) -> Self {
        Self(value)
    }
    /// The number as the script gave it.
    #[must_use]
    pub const fn value(self) -> f64 {
        self.0
    }
}
impl PartialEq for MprisNumber {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}
impl Eq for MprisNumber {}

/// Whether a player supports something, as its `Can*` properties say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(into = "bool", from = "bool")]
pub enum Ability {
    /// The player supports it.
    Able,
    /// The player does not, or has not said it does.
    #[default]
    Unable,
}
impl From<bool> for Ability {
    fn from(able: bool) -> Self {
        if able { Self::Able } else { Self::Unable }
    }
}
impl From<Ability> for bool {
    fn from(ability: Ability) -> Self {
        ability == Ability::Able
    }
}

/// The address of the cover of the track a player is on, as the player publishes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtUrl(String);
impl ArtUrl {
    /// Wraps a cover address as reported.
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
    art_url: Option<ArtUrl>,
    volume: Option<MprisNumber>,
    position: Option<MprisNumber>,
    length: Option<MprisNumber>,
    can_seek: Ability,
    can_control: Ability,
    can_go_next: Ability,
    can_go_previous: Ability,
    track_id: Option<TrackId>,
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
            art_url: None,
            volume: None,
            position: None,
            length: None,
            can_seek: Ability::Unable,
            can_control: Ability::Unable,
            can_go_next: Ability::Unable,
            can_go_previous: Ability::Unable,
            track_id: None,
        }
    }

    /// Records what the player is doing.
    pub const fn set_status(&mut self, status: PlaybackStatus) {
        self.status = status;
    }

    /// The name the player is published under, as given to [`PlayerState::new`].
    #[must_use]
    pub const fn name(&self) -> &PlayerName {
        &self.name
    }

    /// What the player is doing.
    #[must_use]
    pub const fn status(&self) -> &PlaybackStatus {
        &self.status
    }
    /// Records the title of the track the player is on.
    pub fn set_track_name(&mut self, track_name: Option<TrackName>) {
        self.track_name = track_name;
    }
    /// Records the artist of the track the player is on.
    pub fn set_artist(&mut self, artist: Option<TrackArtist>) {
        self.artist = artist;
    }
    /// Records the cover address of the track the player is on.
    pub fn set_art_url(&mut self, art_url: Option<ArtUrl>) {
        self.art_url = art_url;
    }
    /// Records the volume, from 0 to 1, or that the player has none.
    pub const fn set_volume(&mut self, volume: Option<MprisNumber>) {
        self.volume = volume;
    }
    /// Records the playback position in seconds, or that it is not known.
    pub const fn set_position(&mut self, position: Option<MprisNumber>) {
        self.position = position;
    }
    /// Records the length of the track in seconds, or that it is not known.
    pub const fn set_length(&mut self, length: Option<MprisNumber>) {
        self.length = length;
    }
    /// Records whether the player can seek.
    pub const fn set_can_seek(&mut self, can_seek: Ability) {
        self.can_seek = can_seek;
    }
    /// Records whether the player can be controlled.
    pub const fn set_can_control(&mut self, can_control: Ability) {
        self.can_control = can_control;
    }
    /// Records whether the player has a next track to skip to.
    pub const fn set_can_go_next(&mut self, can_go_next: Ability) {
        self.can_go_next = can_go_next;
    }
    /// Records whether the player has a previous track to go back to.
    pub const fn set_can_go_previous(&mut self, can_go_previous: Ability) {
        self.can_go_previous = can_go_previous;
    }
    /// Records the identifier of the track the player is on.
    pub fn set_track_id(&mut self, track_id: Option<TrackId>) {
        self.track_id = track_id;
    }

    /// The volume, from 0 to 1, if the player has one.
    #[must_use]
    pub const fn volume(&self) -> Option<MprisNumber> {
        self.volume
    }
    /// The playback position in seconds, while it is polled.
    #[must_use]
    pub const fn position(&self) -> Option<MprisNumber> {
        self.position
    }
    /// The length of the track in seconds, if known.
    #[must_use]
    pub const fn length(&self) -> Option<MprisNumber> {
        self.length
    }
    /// Whether the player can seek.
    #[must_use]
    pub const fn can_seek(&self) -> Ability {
        self.can_seek
    }
    /// Whether the player can be controlled.
    #[must_use]
    pub const fn can_control(&self) -> Ability {
        self.can_control
    }
    /// Whether the player has a next track to skip to.
    #[must_use]
    pub const fn can_go_next(&self) -> Ability {
        self.can_go_next
    }
    /// Whether the player has a previous track to go back to.
    #[must_use]
    pub const fn can_go_previous(&self) -> Ability {
        self.can_go_previous
    }
    /// The identifier of the track the player is on, if it reported one.
    #[must_use]
    pub const fn track_id(&self) -> Option<&TrackId> {
        self.track_id.as_ref()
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

/// What a script asks a media player to do: a method of `org.mpris.MediaPlayer2.Player` or a write
/// of its `Volume`.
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
    /// Moves the position by this many seconds, forward or back.
    Seek(MprisNumber),
    /// Moves to this many seconds from the start of the track.
    SetPosition(MprisNumber),
    /// Sets the volume, from 0 to 1.
    SetVolume(MprisNumber),
    /// Adds this to the volume, keeping the result from 0 to 1.
    StepVolume(MprisNumber),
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

    #[test]
    fn a_control_with_a_number_serializes_to_the_form_scripts_build() {
        for (command, expected) in [
            (
                MprisCommand::Seek(MprisNumber::new(10.0)),
                r#"{"Seek":10.0}"#,
            ),
            (
                MprisCommand::SetVolume(MprisNumber::new(0.5)),
                r#"{"SetVolume":0.5}"#,
            ),
        ] {
            let control = MprisControl::new(PlayerName::new("spotify"), command);
            let json = serde_json::to_string(&control).unwrap();
            assert_eq!(
                json,
                format!(r#"{{"player":"spotify","command":{expected}}}"#)
            );
            assert_eq!(
                serde_json::from_str::<MprisControl>(&json).unwrap(),
                control
            );
        }
    }

    #[test]
    fn a_number_is_equal_to_itself_even_when_it_is_not_a_number() {
        assert_eq!(MprisNumber::new(f64::NAN), MprisNumber::new(f64::NAN));
        assert_ne!(MprisNumber::new(1.0), MprisNumber::new(2.0));
        assert_ne!(MprisNumber::new(0.0), MprisNumber::new(-0.0));
    }

    #[test]
    fn an_ability_serializes_as_a_bool() {
        assert_eq!(serde_json::to_string(&Ability::Able).unwrap(), "true");
        assert_eq!(serde_json::to_string(&Ability::Unable).unwrap(), "false");
        assert_eq!(
            serde_json::from_str::<Ability>("true").unwrap(),
            Ability::Able
        );
        assert_eq!(Ability::default(), Ability::Unable);
    }

    #[test]
    fn a_new_player_knows_nothing_about_its_controls() {
        let player = PlayerState::new(PlayerName::new("spotify"));
        assert_eq!(player.volume(), None);
        assert_eq!(player.can_seek(), Ability::Unable);
        assert_eq!(player.track_id(), None);
    }
}
