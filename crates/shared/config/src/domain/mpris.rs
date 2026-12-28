//! The `[mpris]` table of `config.toml`: which media player is the active one while the user
//! has picked none.
use serde::{Deserialize, Serialize};

/// What ranks the players against each other.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum PlayerPriority {
    /// A playing player beats a paused one, which beats a stopped one.
    #[default]
    Status,
    /// The status is ignored: the player discovered first stays.
    Discovery,
}

/// What happens when the active player pauses.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum PauseBehaviour {
    /// It gives way to a playing player.
    #[default]
    Switch,
    /// It counts as playing until it stops or leaves the bus.
    Keep,
}

/// How much the `preferred` list weighs against the status.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum PreferredMode {
    /// It only ranks players of the same status.
    #[default]
    Ties,
    /// A listed player beats an unlisted one whatever their status.
    Always,
}

/// The `[mpris]` table: `priority`, `on_pause`, `preferred` and `preferred_mode`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct MprisConfig {
    #[serde(default)]
    priority: PlayerPriority,
    #[serde(default)]
    on_pause: PauseBehaviour,
    #[serde(default)]
    preferred: Vec<String>,
    #[serde(default)]
    preferred_mode: PreferredMode,
}

impl MprisConfig {
    /// What ranks the players.
    #[must_use]
    pub const fn priority(&self) -> PlayerPriority {
        self.priority
    }

    /// What happens when the active player pauses.
    #[must_use]
    pub const fn on_pause(&self) -> PauseBehaviour {
        self.on_pause
    }

    /// The preferred player names, the most preferred first.
    #[must_use]
    pub fn preferred(&self) -> &[String] {
        &self.preferred
    }

    /// How much the preferred list weighs against the status.
    #[must_use]
    pub const fn preferred_mode(&self) -> PreferredMode {
        self.preferred_mode
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(content: &str) -> Result<MprisConfig, toml::de::Error> {
        toml::from_str(content)
    }

    #[test]
    fn an_empty_table_ranks_by_status_switches_on_pause_and_prefers_none() {
        let mpris = parse("").unwrap();
        assert_eq!(mpris.priority(), PlayerPriority::Status);
        assert_eq!(mpris.on_pause(), PauseBehaviour::Switch);
        assert_eq!(mpris.preferred(), [""; 0]);
        assert_eq!(mpris.preferred_mode(), PreferredMode::Ties);
        assert_eq!(mpris, MprisConfig::default());
    }

    #[test]
    fn every_key_is_read() {
        let mpris = parse(
            "priority = \"discovery\"\non_pause = \"keep\"\n\
             preferred = [\"spotify\", \"firefox\"]\npreferred_mode = \"always\"",
        )
        .unwrap();
        assert_eq!(mpris.priority(), PlayerPriority::Discovery);
        assert_eq!(mpris.on_pause(), PauseBehaviour::Keep);
        assert_eq!(mpris.preferred(), ["spotify", "firefox"]);
        assert_eq!(mpris.preferred_mode(), PreferredMode::Always);
    }

    #[test]
    fn an_unknown_value_is_rejected() {
        for content in [
            "priority = \"playing\"",
            "on_pause = \"stay\"",
            "preferred_mode = \"never\"",
            "preferred = \"spotify\"",
        ] {
            assert!(parse(content).is_err(), "{content}");
        }
    }
}
