//! Tests of the built-in mpris widget in a vertical bar, run against the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::collect_texts;
use super::vertical_bar_helper_tests::{init_in_bar, render_in_bar, vertical_bar};
use cranky_config::domain::Config;
use cranky_events::core::PointerButton;
use cranky_events::signals::SignalHub;
use cranky_events::state::mpris::{
    MprisState, PlaybackStatus, PlayerName, PlayerState, TrackArtist, TrackName,
};
use cranky_module_runtime::ports::BarView;
use cranky_primitives::{BarName, Edge, FunctionName, ModuleOptions};
use cranky_render::vdom::domain::{UiAction, VNode};
use std::collections::HashMap;

/// The bus name of the one player of the test hub.
const BUS_NAME: &str = "org.mpris.MediaPlayer2.test";

/// A hub with one player named `Test Player` in `status`, on the track `Song` by `Band`.
fn hub_with_player(status: PlaybackStatus) -> SignalHub {
    let mut player = PlayerState::new(PlayerName::new("Test Player"));
    player.set_status(status);
    player.set_track_name(Some(TrackName::new("Song")));
    player.set_artist(Some(TrackArtist::new("Band")));
    let players = HashMap::from([(BUS_NAME.to_string(), player)]);
    let hub = SignalHub::new(Config::default());
    hub.mpris_tx()
        .send(MprisState::new(Some(PlayerName::new(BUS_NAME)), players))
        .unwrap();
    hub
}

/// What the mpris widget of `engine` renders in `bar` over `hub`.
fn render_mpris(engine: &str, hub: &SignalHub, bar: &BarView) -> VNode {
    let mut module = init_in_bar(("mpris", engine), ModuleOptions::default(), bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    render_in_bar(module.as_ref(), bar)
}

/// The texts of `tree` in order.
fn texts(tree: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(tree, &mut texts);
    texts
}

/// The tag, classes and texts of `tree` and of everything under it, tooltips included, ignoring
/// the ids the nodes are given on every render.
fn shape(tree: &VNode) -> String {
    let kids: Vec<_> = tree.children().iter().map(shape).collect();
    let tooltip = tree.tooltip().map(shape);
    format!(
        "{:?}.{:?}.{kids:?}.{tooltip:?}.{:?}",
        tree.tag(),
        tree.class_names(),
        texts(tree)
    )
}

/// The command a left click on `node` runs.
fn left_click_command(node: &VNode) -> String {
    let handlers = node.on_click().expect("a click handler");
    match handlers.get(PointerButton::Left) {
        Some(UiAction::Exec(command)) => command.clone(),
        other => panic!("an exec action: {other:?}"),
    }
}

/// Asserts that the `engine` widget in a bar on `edge` is one play/pause button whose tooltip is
/// the track.
fn assert_one_button_with_the_track(engine: &str, edge: Edge, hub: &SignalHub) {
    let tree = render_mpris(engine, hub, &vertical_bar(edge));
    let [button] = tree.children() else {
        panic!("one button ({engine}, {edge:?}): {tree:?}")
    };
    assert_eq!(texts(button), ["󰏤"], "{engine} {edge:?}");
    let command = left_click_command(button);
    assert_eq!(command, format!("playerctl --player={BUS_NAME} play-pause"));
    let tooltip = button.tooltip().expect("the track tooltip");
    let track = [
        "Title: Song",
        "Artist: Band",
        "Status: playing",
        "Player: Test Player",
    ];
    assert_eq!(texts(tooltip), track, "{engine} {edge:?}");
}

/// A vertical bar shows one play/pause button whose tooltip is the track, whichever the edge.
#[test]
fn test_the_mpris_widget_renders_one_button_with_the_track_as_tooltip_in_a_vertical_bar() {
    let hub = hub_with_player(PlaybackStatus::Playing);
    for engine in ["lua", "rhai"] {
        for edge in [Edge::Left, Edge::Right] {
            assert_one_button_with_the_track(engine, edge, &hub);
        }
    }
}

/// The icon follows the playback status: pause while playing, play otherwise.
#[test]
fn test_the_vertical_mpris_icon_is_play_when_paused() {
    let hub = hub_with_player(PlaybackStatus::Paused);
    for engine in ["lua", "rhai"] {
        let tree = render_mpris(engine, &hub, &vertical_bar(Edge::Left));
        assert_eq!(texts(&tree), ["󰐊"], "{engine}");
    }
}

/// Lua and Rhai render the same tree in a vertical bar, with a player and without.
#[test]
fn test_the_lua_and_the_rhai_mpris_render_the_same_tree_in_a_vertical_bar() {
    let hubs = [
        hub_with_player(PlaybackStatus::Playing),
        SignalHub::new(Config::default()),
    ];
    for hub in &hubs {
        let bar = vertical_bar(Edge::Right);
        let lua = render_mpris("lua", hub, &bar);
        let rhai = render_mpris("rhai", hub, &bar);
        assert_eq!(shape(&lua), shape(&rhai));
    }
}

/// A horizontal bar keeps the buttons and the track text, and an empty hub renders an empty
/// container in both bars.
#[test]
fn test_the_horizontal_mpris_keeps_its_buttons_and_the_empty_state_is_the_same() {
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    let hub = hub_with_player(PlaybackStatus::Playing);
    for engine in ["lua", "rhai"] {
        let tree = render_mpris(engine, &hub, &top);
        assert_eq!(texts(&tree), ["󰒮", "󰏤", "󰒭", "Band — Song"], "{engine}");
        let empty = SignalHub::new(Config::default());
        let horizontal = render_mpris(engine, &empty, &top);
        let vertical = render_mpris(engine, &empty, &vertical_bar(Edge::Left));
        assert!(horizontal.children().is_empty(), "{engine}");
        assert_eq!(shape(&horizontal), shape(&vertical), "{engine}");
    }
}

/// A hub with the players `org.a` (named `Alpha`) and `org.b` (named `Beta`), both playing.
fn hub_with_two_players() -> SignalHub {
    let players = ["a", "b"].map(|key| {
        let name = if key == "a" { "Alpha" } else { "Beta" };
        let mut player = PlayerState::new(PlayerName::new(name));
        player.set_status(PlaybackStatus::Playing);
        (format!("org.{key}"), player)
    });
    let hub = SignalHub::new(Config::default());
    let state = MprisState::new(None, HashMap::from(players));
    hub.mpris_tx().send(state).unwrap();
    hub
}

/// The `playerctl` target of the play/pause button of `tree`.
fn play_pause_player(tree: &VNode) -> String {
    let button = tree
        .children()
        .iter()
        .find(|node| format!("{:?}", node.class_names()).contains("btn-play"))
        .expect("a play/pause button");
    left_click_command(button)
}

/// The cycle buttons switch the player the controls talk to, and wrap around, in both engines.
#[test]
fn test_the_mpris_cycle_buttons_switch_and_wrap_the_active_player_lua_and_rhai() {
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    let hub = hub_with_two_players();
    for engine in ["lua", "rhai"] {
        let mut module = init_in_bar(("mpris", engine), ModuleOptions::default(), &top);
        let signals = module.subscriptions().to_vec();
        module.refresh(&hub, &signals);
        let player = |module: &dyn cranky_module_runtime::ports::AnyModulePort| {
            play_pause_player(&render_in_bar(module, &top))
        };
        assert_eq!(
            player(module.as_ref()),
            "playerctl --player=org.a play-pause"
        );
        for (function, expected) in [
            ("cycle_next", "org.b"),
            ("cycle_next", "org.a"),
            ("cycle_prev", "org.b"),
        ] {
            module.call_function(&FunctionName::new(function)).unwrap();
            let command = format!("playerctl --player={expected} play-pause");
            assert_eq!(player(module.as_ref()), command, "{engine} {function}");
        }
    }
}
