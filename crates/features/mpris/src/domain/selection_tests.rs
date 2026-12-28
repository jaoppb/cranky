use std::collections::HashMap;

use cranky_config::domain::MprisConfig;
use cranky_events::state::mpris::{MprisState, PlaybackStatus, PlayerName, PlayerState};

use super::selection::Selection;
use PlaybackStatus::{Paused, Playing, Stopped, Unknown};

/// The players of a bus and the choice made among them after each change.
struct Bus {
    state: MprisState,
    selection: Selection,
    config: MprisConfig,
}

impl Bus {
    /// An empty bus under the `[mpris]` table `table`.
    fn under(table: &str) -> Self {
        Self {
            state: MprisState::new(None, HashMap::new()),
            selection: Selection::default(),
            config: toml::from_str(table).unwrap(),
        }
    }

    /// The player `name` appears or changes to `status`; the active player that results.
    fn set(&mut self, name: &str, status: PlaybackStatus) -> &str {
        let mut player = PlayerState::new(PlayerName::new(name));
        player.set_status(status);
        self.state.insert_player(name.to_string(), player);
        self.choose()
    }

    fn leave(&mut self, name: &str) -> &str {
        self.state.remove_player(name);
        self.choose()
    }

    fn reload(&mut self, table: &str) -> &str {
        self.config = toml::from_str(table).unwrap();
        self.choose()
    }

    fn choose(&mut self) -> &str {
        self.selection.choose(&mut self.state, &self.config);
        self.state.active_player().map_or("", PlayerName::as_str)
    }
}

#[test]
fn a_playing_player_beats_a_paused_one_which_beats_a_stopped_one() {
    let mut bus = Bus::under("");
    assert_eq!(bus.set("nectarlink", Stopped), "nectarlink");
    assert_eq!(bus.set("mpv", Paused), "mpv");
    assert_eq!(bus.set("spotify", Playing), "spotify");
}

#[test]
fn an_unknown_status_ranks_as_stopped() {
    let mut bus = Bus::under("");
    assert_eq!(bus.set("a", Unknown), "a");
    assert_eq!(bus.set("b", Stopped), "a");
    assert_eq!(bus.set("c", Paused), "c");
}

#[test]
fn an_equal_player_does_not_take_over_the_active_one() {
    let mut bus = Bus::under("");
    bus.set("a", Paused);
    assert_eq!(bus.set("b", Playing), "b");
    assert_eq!(bus.set("a", Playing), "b");
}

#[test]
fn the_first_discovered_of_the_best_takes_over_a_beaten_or_gone_player() {
    let mut bus = Bus::under("");
    bus.set("z", Stopped);
    bus.set("y", Stopped);
    bus.set("b", Stopped);
    assert_eq!(bus.leave("z"), "y");
    bus.set("c", Playing);
    bus.set("b", Playing);
    assert_eq!(bus.set("c", Paused), "b");
    bus.set("y", Playing);
    assert_eq!(bus.set("b", Stopped), "y");
}

#[test]
fn a_player_that_returns_counts_as_newly_discovered() {
    let mut bus = Bus::under("");
    bus.set("a", Paused);
    bus.set("b", Paused);
    bus.set("c", Paused);
    bus.leave("a");
    bus.set("a", Paused);
    assert_eq!(bus.leave("b"), "c");
}

#[test]
fn no_player_leaves_none_active() {
    let mut bus = Bus::under("");
    bus.set("a", Playing);
    assert_eq!(bus.leave("a"), "");
}

#[test]
fn a_paused_player_gives_way_to_a_playing_one() {
    let mut bus = Bus::under("");
    bus.set("a", Playing);
    bus.set("b", Playing);
    assert_eq!(bus.set("a", Paused), "b");
}

#[test]
fn keep_holds_a_player_that_pauses_while_active_until_it_stops() {
    let mut bus = Bus::under("on_pause = \"keep\"");
    bus.set("a", Playing);
    bus.set("b", Playing);
    assert_eq!(bus.set("a", Paused), "a");
    assert_eq!(bus.set("b", Playing), "a");
    assert_eq!(bus.set("a", Playing), "a");
    assert_eq!(bus.set("a", Paused), "a");
    assert_eq!(bus.set("a", Stopped), "b");
}

#[test]
fn keep_lets_go_of_a_held_player_that_leaves() {
    let mut bus = Bus::under("on_pause = \"keep\"");
    bus.set("a", Playing);
    bus.set("b", Paused);
    bus.set("a", Paused);
    assert_eq!(bus.leave("a"), "b");
    assert_eq!(bus.set("c", Playing), "c");
}

#[test]
fn keep_does_not_hold_a_player_that_was_already_paused() {
    let mut bus = Bus::under("on_pause = \"keep\"");
    bus.set("a", Paused);
    assert_eq!(bus.set("b", Playing), "b");
}

#[test]
fn a_reload_from_keep_to_switch_releases_the_held_player() {
    let mut bus = Bus::under("on_pause = \"keep\"");
    bus.set("a", Playing);
    bus.set("b", Playing);
    bus.set("a", Paused);
    assert_eq!(bus.reload(""), "b");
}

#[test]
fn preference_breaks_ties_of_status_only() {
    let mut bus = Bus::under("preferred = [\"spotify\"]");
    bus.set("firefox", Playing);
    assert_eq!(bus.set("spotify", Paused), "firefox");
    assert_eq!(bus.set("spotify", Playing), "spotify");
}

#[test]
fn an_earlier_entry_beats_a_later_one() {
    let mut bus = Bus::under("preferred = [\"spotify\", \"firefox\"]");
    bus.set("mpv", Playing);
    assert_eq!(bus.set("firefox", Playing), "firefox");
    assert_eq!(bus.set("spotify", Playing), "spotify");
    assert_eq!(bus.set("firefox", Playing), "spotify");
}

#[test]
fn preferred_mode_always_beats_the_status() {
    let mut bus = Bus::under("preferred = [\"spotify\", \"mpv\"]\npreferred_mode = \"always\"");
    bus.set("firefox", Playing);
    assert_eq!(bus.set("mpv", Stopped), "mpv");
    assert_eq!(bus.set("spotify", Paused), "spotify");
    assert_eq!(bus.set("mpv", Playing), "spotify");
}

#[test]
fn a_preferred_name_matches_itself_and_its_dotted_suffixes_only() {
    for (name, expected) in [
        ("firefox", "firefox"),
        ("firefox.instance_1_23", "firefox.instance_1_23"),
        ("firefoxdev", "other"),
        ("Firefox", "other"),
    ] {
        let mut bus = Bus::under("preferred = [\"firefox\"]");
        bus.set("other", Playing);
        assert_eq!(bus.set(name, Playing), expected, "{name}");
    }
}

#[test]
fn discovery_ignores_the_status_and_the_pause_setting() {
    let mut bus = Bus::under("priority = \"discovery\"\non_pause = \"keep\"");
    bus.set("a", Stopped);
    assert_eq!(bus.set("b", Playing), "a");
    bus.set("a", Playing);
    assert_eq!(bus.set("a", Paused), "a");
}

#[test]
fn discovery_still_prefers_a_listed_player_in_either_mode() {
    for mode in ["ties", "always"] {
        let mut bus = Bus::under(&format!(
            "priority = \"discovery\"\npreferred = [\"b\"]\npreferred_mode = \"{mode}\""
        ));
        bus.set("a", Playing);
        assert_eq!(bus.set("b", Stopped), "b", "{mode}");
    }
}
