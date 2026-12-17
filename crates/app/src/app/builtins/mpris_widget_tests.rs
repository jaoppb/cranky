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
use cranky_module_runtime::ports::{AnyModulePort, BarView, RenderContext, ScriptArgs, ScriptCtx};
use cranky_primitives::{BarName, Edge, FunctionName, ModuleOptions, MonitorId};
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

/// A hub with the players of `keys` (`org.<key>`, named after the key), all playing, and `active`
/// the player MPRIS reports as active.
fn hub_with_players(keys: &[&str], active: Option<&str>) -> SignalHub {
    let players = keys.iter().map(|key| {
        let mut player = PlayerState::new(PlayerName::new(*key));
        player.set_status(PlaybackStatus::Playing);
        (format!("org.{key}"), player)
    });
    let hub = SignalHub::new(Config::default());
    let state = MprisState::new(
        active.map(|key| PlayerName::new(format!("org.{key}"))),
        players.collect(),
    );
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

/// The player the play/pause button of `module` talks to on `monitor`.
fn player_on(module: &dyn AnyModulePort, bar: &BarView, monitor: &str) -> String {
    let monitor = MonitorId::new(monitor);
    let tree = module.render(&RenderContext::new(&monitor, bar));
    play_pause_player(&tree)
        .strip_prefix("playerctl --player=")
        .and_then(|rest| rest.strip_suffix(" play-pause"))
        .expect("a playerctl command")
        .to_string()
}

/// Clicks the cycle button `function` of `module` on `monitor`.
fn cycle_on(module: &mut dyn AnyModulePort, function: &str, monitor: &str) {
    let ctx = ScriptCtx::click(Some(&MonitorId::new(monitor)));
    module
        .call_function_with_args(&FunctionName::new(function), &ScriptArgs::new(ctx, &[]))
        .unwrap();
}

/// A fresh mpris widget of `engine` in `bar`, refreshed over `hub`.
fn mpris_over(engine: &str, bar: &BarView, hub: &SignalHub) -> Box<dyn AnyModulePort> {
    let mut module = init_in_bar(("mpris", engine), ModuleOptions::default(), bar);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    module
}

fn top_bar() -> BarView {
    BarView::new(BarName::new("top").unwrap(), Edge::Top, 30)
}

/// The cycle buttons switch the player the controls talk to, and wrap around, in both engines.
#[test]
fn test_the_mpris_cycle_buttons_switch_and_wrap_the_active_player_lua_and_rhai() {
    let top = top_bar();
    let hub = hub_with_players(&["a", "b"], None);
    for engine in ["lua", "rhai"] {
        let mut module = mpris_over(engine, &top, &hub);
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.a",
            "{engine}"
        );
        for (function, expected) in [
            ("cycle_next", "org.b"),
            ("cycle_next", "org.a"),
            ("cycle_prev", "org.b"),
        ] {
            cycle_on(module.as_mut(), function, "DP-1");
            let player = player_on(module.as_ref(), &top, "DP-1");
            assert_eq!(player, expected, "{engine} {function}");
        }
    }
}

/// A player whose bus name sorts before the chosen one appearing keeps the chosen one selected.
#[test]
fn test_an_earlier_sorting_player_appearing_keeps_the_selected_player_lua_and_rhai() {
    let top = top_bar();
    for engine in ["lua", "rhai"] {
        let hub = hub_with_players(&["b", "c"], None);
        let mut module = mpris_over(engine, &top, &hub);
        cycle_on(module.as_mut(), "cycle_next", "DP-1");
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.c",
            "{engine}"
        );
        let hub = hub_with_players(&["a", "b", "c"], None);
        let signals = module.subscriptions().to_vec();
        module.refresh(&hub, &signals);
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.c",
            "{engine}"
        );
        cycle_on(module.as_mut(), "cycle_prev", "DP-1");
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.b",
            "{engine}"
        );
    }
}

/// Refreshes `module` over a hub with `keys` on the bus and `active` the active one, and returns the
/// player DP-1 then shows.
fn player_after_refresh(
    module: &mut dyn AnyModulePort,
    bar: &BarView,
    (keys, active): (&[&str], Option<&str>),
) -> String {
    let hub = hub_with_players(keys, active);
    let signals = module.subscriptions().to_vec();
    module.refresh(&hub, &signals);
    player_on(module, bar, "DP-1")
}

/// Removing the selected player falls back to the active one, else the first, never a stale name.
#[test]
fn test_removing_the_selected_player_falls_back_to_a_defined_player_lua_and_rhai() {
    let top = top_bar();
    for engine in ["lua", "rhai"] {
        let hub = hub_with_players(&["a", "b", "c"], Some("c"));
        let mut module = mpris_over(engine, &top, &hub);
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.c",
            "{engine}"
        );
        cycle_on(module.as_mut(), "cycle_next", "DP-1");
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.a",
            "{engine}"
        );
        let with_active = player_after_refresh(module.as_mut(), &top, (&["b", "c"], Some("c")));
        assert_eq!(with_active, "org.c", "{engine}");
        let first = player_after_refresh(module.as_mut(), &top, (&["b", "d"], None));
        assert_eq!(first, "org.b", "{engine}");
    }
}

/// Cycling on one monitor leaves the player shown on another unchanged.
#[test]
fn test_cycling_on_one_monitor_leaves_the_other_monitor_unchanged_lua_and_rhai() {
    let top = top_bar();
    let hub = hub_with_players(&["a", "b", "c"], None);
    for engine in ["lua", "rhai"] {
        let mut module = mpris_over(engine, &top, &hub);
        cycle_on(module.as_mut(), "cycle_next", "DP-2");
        cycle_on(module.as_mut(), "cycle_next", "DP-1");
        cycle_on(module.as_mut(), "cycle_next", "DP-1");
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-1"),
            "org.c",
            "{engine}"
        );
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-2"),
            "org.b",
            "{engine}"
        );
        assert_eq!(
            player_on(module.as_ref(), &top, "DP-3"),
            "org.a",
            "{engine}"
        );
    }
}

/// A hub with one playing player on the track `title` by `artist`.
fn hub_with_track(artist: &str, title: &str) -> SignalHub {
    let mut player = PlayerState::new(PlayerName::new("Test Player"));
    player.set_status(PlaybackStatus::Playing);
    player.set_track_name(Some(TrackName::new(title)));
    player.set_artist(Some(TrackArtist::new(artist)));
    let players = HashMap::from([(BUS_NAME.to_string(), player)]);
    let hub = SignalHub::new(Config::default());
    hub.mpris_tx()
        .send(MprisState::new(Some(PlayerName::new(BUS_NAME)), players))
        .unwrap();
    hub
}

/// A track longer than 30 characters with multibyte ones is cut after its 27th character and
/// gets `...`, never inside a character, so Lua and Rhai show the same non-empty text.
#[test]
fn test_a_long_multibyte_track_is_cut_by_character_lua_and_rhai() {
    let title = format!("x{}", "東京の夜".repeat(6));
    let full = format!("Ñandú — {title}");
    let expected = format!("{}...", full.chars().take(27).collect::<String>());
    let hub = hub_with_track("Ñandú", &title);
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    for engine in ["lua", "rhai"] {
        let shown = texts(&render_mpris(engine, &hub, &top));
        assert_eq!(shown.last(), Some(&expected), "{engine}: {shown:?}");
    }
}

/// A multibyte track of exactly 30 characters is shown whole in both engines, though it is far
/// more than 30 bytes.
#[test]
fn test_a_multibyte_track_of_thirty_characters_is_not_cut_lua_and_rhai() {
    let title = "東".repeat(22);
    let full = format!("Ñandú — {title}");
    assert_eq!(full.chars().count(), 30);
    let hub = hub_with_track("Ñandú", &title);
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    for engine in ["lua", "rhai"] {
        let shown = texts(&render_mpris(engine, &hub, &top));
        assert_eq!(shown.last(), Some(&full), "{engine}: {shown:?}");
    }
}
