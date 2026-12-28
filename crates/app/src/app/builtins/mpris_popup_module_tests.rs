//! Tests of the `mpris_popup` module: its three rows, the controls they send and how a row the
//! player cannot do is drawn, each run against both the Lua and the Rhai script so the two stay
//! mirrored.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::Config;
use cranky_events::core::PointerButton;
use cranky_events::signals::SignalHub;
use cranky_events::state::mpris::{
    Ability, ArtUrl, MprisCommand, MprisControl, MprisNumber, MprisState, PlaybackStatus,
    PlayerName, PlayerState, TrackArtist, TrackId, TrackName,
};
use cranky_images::domain::source::ImageSrc;
use cranky_module_runtime::ports::{AnyModulePort, ScriptArgs, ScriptCtx};
use cranky_mpris::adapters::zbus::MprisRequests;
use cranky_primitives::{DynamicValue, FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{NodeTag, UiAction, VNode, VNodeKind};
use std::collections::HashMap;

const ENGINES: [&str; 2] = ["lua", "rhai"];
const PLAYER: &str = "org.mpris.MediaPlayer2.test";

/// A player that can do everything, 75 s into a 3725 s track at 40% volume.
fn able_player() -> PlayerState {
    let mut player = PlayerState::new(PlayerName::new("Test Player"));
    player.set_status(PlaybackStatus::Playing);
    player.set_track_name(Some(TrackName::new(
        "A very long song title that is not cut",
    )));
    player.set_artist(Some(TrackArtist::new("Band")));
    player.set_can_seek(Ability::Able);
    player.set_can_control(Ability::Able);
    player.set_can_go_next(Ability::Able);
    player.set_can_go_previous(Ability::Able);
    player.set_volume(Some(MprisNumber::new(0.4)));
    player.set_position(Some(MprisNumber::new(75.0)));
    player.set_length(Some(MprisNumber::new(3725.0)));
    player.set_track_id(Some(TrackId::new("/track/1")));
    player
}

/// The popup of `engine` for the player `PLAYER`, refreshed over a hub holding `player`.
fn popup_with(engine: &str, player: Option<PlayerState>) -> Box<dyn AnyModulePort> {
    let env = get_test_env();
    let options = ModuleOptions::new(HashMap::from([(
        "player".to_string(),
        DynamicValue::from(PLAYER),
    )]));
    let mut module = init_builtin(&env, ("mpris_popup", engine), options);
    let players = player.map_or_else(HashMap::new, |state| {
        HashMap::from([(PLAYER.to_string(), state)])
    });
    let hub = SignalHub::new(Config::default());
    let state = MprisState::new(Some(PlayerName::new(PLAYER)), players);
    hub.mpris_tx().send(state).unwrap();
    let signals = module.subscriptions().to_vec();
    module.refresh(&hub, &signals);
    module
}

/// The four rows of the popup of `module`: the track, the seek, the transport and the volume.
fn rows(module: &dyn AnyModulePort) -> Vec<VNode> {
    let root = render_on(module, "DP-1");
    assert_eq!(root.children().len(), 3, "{root:?}");
    root.children().to_vec()
}

/// The transport buttons beside the cover.
fn transport(rows: &[VNode]) -> &[VNode] {
    rows[0].children()[1].children()[1].children()
}

fn texts(node: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(node, &mut texts);
    texts
}

fn classes(node: &VNode) -> String {
    format!("{:?}", node.class_names())
}

fn left_action(node: &VNode) -> Option<UiAction> {
    node.on_click()?.get(PointerButton::Left).cloned()
}

/// The control a left click on `node` sends.
fn control_of(node: &VNode) -> MprisControl {
    match left_action(node) {
        Some(UiAction::Mpris(control)) => control,
        other => panic!("an mpris action: {other:?}"),
    }
}

fn control(command: MprisCommand) -> MprisControl {
    MprisControl::new(PlayerName::new(PLAYER), command)
}

fn number(value: f64) -> MprisNumber {
    MprisNumber::new(value)
}

fn slider_of(row: &VNode) -> &VNode {
    row.children()
        .iter()
        .find(|child| child.tag() == NodeTag::Slider)
        .expect("a slider")
}

/// The function the slider of `row` calls on a change, if it calls one.
fn slider_call(row: &VNode) -> Option<String> {
    let VNodeKind::Progress {
        slider: Some(spec), ..
    } = slider_of(row).kind()
    else {
        panic!("not a slider");
    };
    match spec.on_change() {
        Some(UiAction::ScriptCall(call)) => Some(format!("{call:?}")),
        _ => None,
    }
}

#[test]
fn the_seek_buttons_move_the_position_by_ten_seconds() {
    for engine in ENGINES {
        let module = popup_with(engine, Some(able_player()));
        let rows = rows(module.as_ref());
        let [back, _, _, _, forward] = rows[1].children() else {
            panic!("{engine}: five seek children");
        };
        assert_eq!(control_of(back), control(MprisCommand::Seek(number(-10.0))));
        assert_eq!(
            control_of(forward),
            control(MprisCommand::Seek(number(10.0)))
        );
    }
}

#[test]
fn the_transport_buttons_send_previous_play_pause_and_next() {
    for engine in ENGINES {
        let module = popup_with(engine, Some(able_player()));
        let sent: Vec<_> = transport(&rows(module.as_ref()))
            .iter()
            .map(control_of)
            .collect();
        let expected = [
            control(MprisCommand::Previous),
            control(MprisCommand::PlayPause),
            control(MprisCommand::Next),
        ];
        assert_eq!(sent, expected, "{engine}");
    }
}

#[test]
fn the_play_pause_glyph_follows_the_status() {
    let cases = [
        (PlaybackStatus::Playing, "󰏤"),
        (PlaybackStatus::Paused, "󰐊"),
        (PlaybackStatus::Stopped, "󰐊"),
    ];
    for engine in ENGINES {
        for (status, glyph) in cases.clone() {
            let mut player = able_player();
            player.set_status(status);
            let module = popup_with(engine, Some(player));
            let shown = texts(&transport(&rows(module.as_ref()))[1]);
            assert_eq!(shown, [glyph], "{engine} {glyph}");
        }
    }
}

#[test]
fn the_volume_buttons_step_by_five_percent() {
    for engine in ENGINES {
        let module = popup_with(engine, Some(able_player()));
        let rows = rows(module.as_ref());
        let [lower, _, raise, _] = rows[2].children() else {
            panic!("{engine}: four volume children");
        };
        let step = |delta| control(MprisCommand::StepVolume(number(delta)));
        assert_eq!(control_of(lower), step(-0.05), "{engine}");
        assert_eq!(control_of(raise), step(0.05), "{engine}");
    }
}

#[test]
fn the_first_row_shows_the_whole_track_artist_and_player() {
    for engine in ENGINES {
        let module = popup_with(engine, Some(able_player()));
        let shown = texts(&rows(module.as_ref())[0].children()[1].children()[0]);
        let expected = [
            "A very long song title that is not cut",
            "Test Player",
            "Band",
        ];
        assert_eq!(shown, expected, "{engine}");
    }
}

#[test]
fn the_times_are_minutes_and_seconds_and_hours_from_an_hour() {
    for engine in ENGINES {
        let module = popup_with(engine, Some(able_player()));
        assert_eq!(
            texts(&rows(module.as_ref())[1]),
            ["-10s", "1:15", "1:02:05", "+10s"],
            "{engine}"
        );
        let mut bare = able_player();
        bare.set_position(None);
        bare.set_length(None);
        let module = popup_with(engine, Some(bare));
        assert_eq!(
            texts(&rows(module.as_ref())[1]),
            ["-10s", "0:00", "--:--", "+10s"],
            "{engine}"
        );
    }
}

/// Calls `function` of `module` as a slider ctx for `value`.
fn drag(module: &mut dyn AnyModulePort, function: &str, value: f64) {
    let ctx = ScriptCtx::slider(&MonitorId::new("DP-1"), value, "drag");
    let args = ScriptArgs::new(ctx, &[]);
    module
        .call_function_with_args(&FunctionName::new(function), &args)
        .unwrap();
}

#[test]
fn both_sliders_send_while_dragged_through_sys_mpris() {
    for engine in ENGINES {
        let mut module = popup_with(engine, Some(able_player()));
        let rows = rows(module.as_ref());
        assert_eq!(
            slider_call(&rows[1])
                .as_deref()
                .map(|call| call.contains("seek_to")),
            Some(true)
        );
        assert_eq!(
            slider_call(&rows[2])
                .as_deref()
                .map(|call| call.contains("volume_to")),
            Some(true)
        );
        drag(module.as_mut(), "seek_to", 120.0);
        drag(module.as_mut(), "volume_to", 25.0);
        let expected = [
            control(MprisCommand::SetPosition(number(120.0))),
            control(MprisCommand::SetVolume(number(0.25))),
        ];
        assert_eq!(module.take_mpris_controls(), expected, "{engine}");
    }
}

#[test]
fn a_row_the_player_cannot_do_is_disabled_without_handlers() {
    let mut cannot_seek = able_player();
    cannot_seek.set_can_seek(Ability::Unable);
    let mut no_length = able_player();
    no_length.set_length(None);
    for engine in ENGINES {
        assert_inert(engine, cannot_seek.clone(), 1);
        assert_inert(engine, no_length.clone(), 1);
    }
}

/// Asserts that the row `index` of the popup of `engine` for `player` is disabled and inert.
fn assert_inert(engine: &str, player: PlayerState, index: usize) {
    let module = popup_with(engine, Some(player));
    let row = &rows(module.as_ref())[index];
    let inert = row
        .children()
        .iter()
        .filter(|child| !classes(child).contains("time") && !classes(child).contains("value"));
    for child in inert {
        assert!(classes(child).contains("disabled"), "{engine}: {child:?}");
    }
    assert_eq!(slider_call(row), None, "{engine}");
    assert!(
        row.children()
            .iter()
            .all(|child| left_action(child).is_none()),
        "{engine}"
    );
}

#[test]
fn the_volume_row_is_disabled_without_control_or_volume() {
    let mut uncontrolled = able_player();
    uncontrolled.set_can_control(Ability::Unable);
    let mut mute = able_player();
    mute.set_volume(None);
    for engine in ENGINES {
        assert_inert(engine, uncontrolled.clone(), 2);
        assert_inert(engine, mute.clone(), 2);
        let module = popup_with(engine, Some(able_player()));
        assert!(
            !classes(slider_of(&rows(module.as_ref())[2])).contains("disabled"),
            "{engine}"
        );
        assert!(
            !classes(slider_of(&rows(module.as_ref())[1])).contains("disabled"),
            "{engine}"
        );
    }
}

#[test]
fn the_volume_row_shows_the_percent() {
    for engine in ENGINES {
        let module = popup_with(engine, Some(able_player()));
        assert_eq!(
            texts(&rows(module.as_ref())[2]),
            ["-", "+", "40"],
            "{engine}"
        );
    }
}

#[test]
fn a_player_missing_from_the_signal_renders_the_empty_root() {
    for engine in ENGINES {
        let module = popup_with(engine, None);
        let root = render_on(module.as_ref(), "DP-1");
        assert!(root.children().is_empty(), "{engine}: {root:?}");
        assert!(classes(&root).contains("root"), "{engine}");
    }
}

/// `able_player` with the cover at `url`.
fn player_with_art(url: &str) -> PlayerState {
    let mut player = able_player();
    player.set_art_url(Some(ArtUrl::new(url)));
    player
}

/// Whether `node` or anything under it is a picture.
fn has_image(node: &VNode) -> bool {
    matches!(node.kind(), VNodeKind::Image { .. }) || node.children().iter().any(has_image)
}

/// The tag, classes, left click and texts of `node` and everything under it, without the ids a
/// render gives each node, so two renders of the same rows compare equal.
fn shape(node: &VNode) -> String {
    let kids: Vec<_> = node.children().iter().map(shape).collect();
    let texts = if kids.is_empty() {
        texts(node)
    } else {
        Vec::new()
    };
    let click = left_action(node);
    format!(
        "{:?} {} {click:?} {texts:?} {kids:?}",
        node.tag(),
        classes(node)
    )
}

/// The shape of `rows` from the second on, which hold no cover.
fn controls_shape(rows: &[VNode]) -> Vec<String> {
    rows.iter().skip(1).map(shape).collect()
}

#[test]
fn a_player_with_art_shows_the_cover_left_of_the_track_lines() {
    let url = "https://example.org/cover.jpg";
    for engine in ENGINES {
        let module = popup_with(engine, Some(player_with_art(url)));
        let rows = rows(module.as_ref());
        assert!(classes(&rows[0]).contains("track"), "{engine}");
        let [cover, info] = rows[0].children() else {
            panic!("{engine}: a cover and the lines");
        };
        let VNodeKind::Image { data, src, .. } = cover.kind() else {
            panic!("{engine}: the first child is a picture: {cover:?}");
        };
        assert!(data.as_slice().is_empty(), "{engine}");
        assert_eq!(src.as_ref(), Some(&ImageSrc::new(url)), "{engine}");
        assert!(classes(cover).contains("cover"), "{engine}");
        assert!(classes(info).contains("info"), "{engine}");
        assert_eq!(
            texts(&info.children()[0]),
            [
                "A very long song title that is not cut",
                "Test Player",
                "Band"
            ],
            "{engine}"
        );
    }
}

/// Asserts `node` is the cover-sized box with the music glyph.
fn assert_placeholder(node: &VNode, engine: &str) {
    assert_eq!(node.tag(), NodeTag::Flex, "{engine}: {node:?}");
    assert!(classes(node).contains("cover"), "{engine}");
    assert!(classes(node).contains("placeholder"), "{engine}");
    assert_eq!(texts(node), ["󰎇"], "{engine}");
}

#[test]
fn a_player_without_art_shows_the_placeholder_in_the_covers_place() {
    for engine in ENGINES {
        let module = popup_with(engine, Some(able_player()));
        let root = render_on(module.as_ref(), "DP-1");
        assert!(!has_image(&root), "{engine}: {root:?}");
        let [placeholder, info] = root.children()[0].children() else {
            panic!("{engine}: a placeholder and the lines");
        };
        assert_placeholder(placeholder, engine);
        assert!(classes(info).contains("info"), "{engine}");
    }
}

#[test]
fn a_cover_carries_the_placeholder_for_when_it_cannot_load() {
    for engine in ENGINES {
        let module = popup_with(engine, Some(player_with_art("https://example.org/a")));
        let rows = rows(module.as_ref());
        let VNodeKind::Image {
            fallback: Some(fallback),
            ..
        } = rows[0].children()[0].kind()
        else {
            panic!("{engine}: a picture with a fallback: {rows:?}");
        };
        assert_placeholder(fallback, engine);
    }
}

#[test]
fn an_address_that_cannot_load_leaves_the_other_rows_as_without_art() {
    for engine in ENGINES {
        let plain = popup_with(engine, Some(able_player()));
        let broken = popup_with(engine, Some(player_with_art("not a url")));
        assert_eq!(
            controls_shape(&rows(broken.as_ref())),
            controls_shape(&rows(plain.as_ref())),
            "{engine}"
        );
    }
}

#[test]
fn a_skip_the_player_refuses_is_disabled_and_play_pause_stays_live() {
    let mut player = able_player();
    player.set_can_go_next(Ability::Unable);
    player.set_can_go_previous(Ability::Unable);
    for engine in ENGINES {
        let module = popup_with(engine, Some(player.clone()));
        let rows = rows(module.as_ref());
        let [previous, play, next] = transport(&rows) else {
            panic!("{engine}: three transport buttons");
        };
        for refused in [previous, next] {
            assert!(classes(refused).contains("disabled"), "{engine}");
            assert_eq!(left_action(refused), None, "{engine}");
        }
        assert_eq!(control_of(play), control(MprisCommand::PlayPause));
    }
}

#[test]
fn a_volume_the_player_cannot_set_reads_off() {
    let mut player = able_player();
    player.set_volume(None);
    for engine in ENGINES {
        let module = popup_with(engine, Some(player.clone()));
        let shown = texts(&rows(module.as_ref())[2]);
        assert_eq!(shown, ["-", "+", "off"], "{engine}");
    }
}

/// The popup shows the time and volume asked for as soon as they are published.
#[test]
fn a_requested_position_and_volume_show_before_the_player_reports_them() {
    for engine in ENGINES {
        let env = get_test_env();
        let options = ModuleOptions::new(HashMap::from([(
            "player".to_string(),
            DynamicValue::from(PLAYER),
        )]));
        let mut module = init_builtin(&env, ("mpris_popup", engine), options);
        let hub = SignalHub::new(Config::default());
        let players = HashMap::from([(PLAYER.to_string(), able_player())]);
        hub.mpris_tx().send(MprisState::new(None, players)).unwrap();
        cranky_test_utils::block_on(async {
            let requests = MprisRequests::new(hub.mpris_tx());
            let seek = control(MprisCommand::Seek(number(25.0)));
            let louder = control(MprisCommand::SetVolume(number(0.6)));
            assert!(requests.publish(&seek).is_some());
            assert!(requests.publish(&louder).is_some());
        });
        let signals = module.subscriptions().to_vec();
        module.refresh(&hub, &signals);
        let rows = rows(module.as_ref());
        assert_eq!(texts(&rows[1])[1], "1:40", "{engine}");
        assert_eq!(texts(&rows[2]).last().unwrap(), "60", "{engine}");
    }
}
