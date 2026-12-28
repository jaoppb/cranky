//! Which player is the active one, as the `[mpris]` table ranks them.
use cranky_config::domain::{MprisConfig, PauseBehaviour, PlayerPriority, PreferredMode};
use cranky_events::state::mpris::{MprisState, PlaybackStatus, PlayerName};

/// How well a player ranks: the first number decides, the second breaks its ties.
type Rank = (usize, usize);

const PLAYING: usize = 2;
const PAUSED: usize = 1;
const STOPPED: usize = 0;

/// What choosing the active player needs to remember between one change and the next.
#[derive(Debug, Default)]
pub struct Selection {
    /// The players on the bus, the one discovered first at the front.
    order: Vec<String>,
    /// The active player, when it was playing at the last choice.
    playing: Option<PlayerName>,
    /// The active player that paused and, as `on_pause = "keep"` asks, still counts as playing.
    held: Option<PlayerName>,
}

impl Selection {
    /// Makes the best ranked player of `state` its active one. The active player stays while
    /// none ranks above it; else the first discovered of the best takes over.
    pub fn choose(&mut self, state: &mut MprisState, config: &MprisConfig) {
        self.follow_players(state);
        self.hold_the_paused(state, config);
        let chosen = self.best(state, config);
        self.playing = chosen
            .clone()
            .filter(|name| status_of(state, name.as_str()) == Some(&PlaybackStatus::Playing));
        state.set_active_player(chosen);
    }

    fn follow_players(&mut self, state: &MprisState) {
        let players = state.players();
        self.order.retain(|name| players.contains_key(name));
        let mut new: Vec<String> = players
            .keys()
            .filter(|name| !self.order.contains(name))
            .cloned()
            .collect();
        new.sort();
        self.order.append(&mut new);
    }

    /// Holds the active player of `state` while it stays paused after playing as the active one.
    fn hold_the_paused(&mut self, state: &MprisState, config: &MprisConfig) {
        let keeps = config.on_pause() == PauseBehaviour::Keep
            && config.priority() == PlayerPriority::Status;
        self.held = state.active_player().cloned().filter(|active| {
            let was_playing = self.playing.as_ref() == Some(active);
            let was_held = self.held.as_ref() == Some(active);
            keeps
                && (was_playing || was_held)
                && status_of(state, active.as_str()) == Some(&PlaybackStatus::Paused)
        });
    }

    fn best(&self, state: &MprisState, config: &MprisConfig) -> Option<PlayerName> {
        let rank = |name: &str| self.rank(config, (name, status_of(state, name)));
        let best = self.order.iter().map(|name| rank(name)).max()?;
        let shown = state
            .active_player()
            .filter(|name| state.players().contains_key(name.as_str()))
            .filter(|name| rank(name.as_str()) == best);
        shown.cloned().or_else(|| {
            let first = self.order.iter().find(|name| rank(name) == best);
            first.map(PlayerName::new)
        })
    }

    fn rank(&self, config: &MprisConfig, player: (&str, Option<&PlaybackStatus>)) -> Rank {
        let (name, status) = player;
        let preference = preference(config.preferred(), name);
        if config.priority() == PlayerPriority::Discovery {
            return (preference, STOPPED);
        }
        let held = self.held.as_ref().is_some_and(|held| held.as_str() == name);
        let status = match status {
            Some(PlaybackStatus::Playing) => PLAYING,
            Some(PlaybackStatus::Paused) if held => PLAYING,
            Some(PlaybackStatus::Paused) => PAUSED,
            _ => STOPPED,
        };
        match config.preferred_mode() {
            PreferredMode::Ties => (status, preference),
            PreferredMode::Always => (preference, status),
        }
    }
}

fn status_of<'state>(state: &'state MprisState, name: &str) -> Option<&'state PlaybackStatus> {
    state
        .players()
        .get(name)
        .map(cranky_events::state::mpris::PlayerState::status)
}

/// How much `preferred` favours the player `name`: more the earlier its entry is, and nothing
/// without one. An entry names a player, or the part of its name before a `.`.
fn preference(preferred: &[String], name: &str) -> usize {
    let listed = preferred.iter().position(|entry| {
        name.strip_prefix(entry.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    });
    listed.map_or(0, |index| preferred.len().saturating_sub(index))
}
