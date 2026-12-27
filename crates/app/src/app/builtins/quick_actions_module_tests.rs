//! Tests of the built-in `quick_actions` module, each one run against both the Lua and the Rhai
//! script.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::Config;
use cranky_events::core::PointerButton;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::audio::{
    AudioChange, AudioDevice, AudioRequest, AudioState, AudioTarget, Mute,
};
use cranky_events::state::brightness::{BrightnessChange, BrightnessState, MonitorBrightness};
use cranky_events::state::mpris::{MprisState, PlayerName, PlayerState};
use cranky_events::state::notifications::{NotificationsState, Service};
use cranky_module_runtime::ports::{AnyModulePort, ScriptArgs, ScriptCtx};
use cranky_primitives::{DynamicValue, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{ScriptCall, UiAction, VNode, VNodeKind};
use std::collections::{BTreeMap, HashMap};

const ENGINES: [&str; 2] = ["lua", "rhai"];

/// Which of the sources a hub holds: a player, a sink of this volume and mute, a backlight, a
/// notification service that receives.
#[derive(Clone, Copy)]
struct Sources {
    player: Option<()>,
    sink: Option<(u32, Mute)>,
    backlight: Option<u8>,
    service: Option<()>,
}

const NOTHING: Sources = Sources {
    player: None,
    sink: None,
    backlight: None,
    service: None,
};

const EVERYTHING: Sources = Sources {
    player: Some(()),
    sink: Some((50, Mute::Unmuted)),
    backlight: Some(40),
    service: Some(()),
};

fn hub_with(sources: Sources) -> SignalHub {
    let hub = SignalHub::new(Config::default());
    if sources.player.is_some() {
        let player = PlayerState::new(PlayerName::new("player"));
        let players = HashMap::from([("player".to_string(), player)]);
        hub.mpris_tx().send(MprisState::new(None, players)).unwrap();
    }
    if let Some((volume, muted)) = sources.sink {
        let sink = AudioDevice::new(("alsa".into(), "Speakers".into()), volume, muted);
        hub.audio_tx()
            .send(AudioState::connected(Some(sink), None))
            .unwrap();
    }
    if let Some(percent) = sources.backlight {
        let monitor = MonitorBrightness::new(percent, "bl".to_string());
        let map = BTreeMap::from([("DP-1".to_string(), monitor)]);
        hub.brightness_tx().send(BrightnessState::new(map)).unwrap();
    }
    if sources.service.is_some() {
        let state = NotificationsState::new(Service::Available, Vec::new());
        hub.notifications_tx().send(state).unwrap();
    }
    hub
}

fn sections(names: &[DynamicValue]) -> ModuleOptions {
    ModuleOptions::new(HashMap::from([(
        "sections".to_string(),
        DynamicValue::Array(names.to_vec()),
    )]))
}

fn text(name: &str) -> DynamicValue {
    DynamicValue::String(name.to_string())
}

fn listed(names: &[&str]) -> ModuleOptions {
    let names: Vec<DynamicValue> = names.iter().map(|name| text(name)).collect();
    sections(&names)
}

fn panel(engine: &str, options: ModuleOptions, hub: &SignalHub) -> Box<dyn AnyModulePort> {
    let env = get_test_env();
    let mut module = init_builtin(&env, ("quick_actions", engine), options);
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    module
}

fn render(engine: &str, options: ModuleOptions, sources: Sources) -> VNode {
    render_on(panel(engine, options, &hub_with(sources)).as_ref(), "DP-1")
}

/// Every module `tree` embeds, by name, with its instance and options.
fn embeds(tree: &VNode) -> Vec<(String, Option<String>, ModuleOptions)> {
    let mut found = Vec::new();
    if let VNodeKind::Module {
        name,
        instance_id,
        options,
    } = tree.kind()
    {
        found.push((
            name.as_str().to_string(),
            instance_id.as_ref().map(|id| id.as_str().to_string()),
            options.clone(),
        ));
    }
    found.extend(tree.children().iter().flat_map(embeds));
    found
}

/// The kind of each section of `tree`, in order: the embedded module or the slider's row.
fn shown(tree: &VNode) -> Vec<String> {
    tree.children()
        .iter()
        .map(|section| match embeds(section).first() {
            Some((name, ..)) => name.clone(),
            None => row_kind(section),
        })
        .collect()
}

fn row_kind(row: &VNode) -> String {
    match slider_call(row).function().as_str() {
        "volume_changed" => "volume".to_string(),
        "brightness_changed" => "brightness".to_string(),
        other => other.to_string(),
    }
}

/// The child at `index` of `node`.
fn child(node: &VNode, index: usize) -> &VNode {
    node.children().get(index).expect("a child")
}

/// The icon plate and the slider in the body of a slider row's card.
fn controls(card: &VNode) -> (&VNode, &VNode) {
    let row = child(child(card, 1), 0);
    (child(row, 0), child(row, 1))
}

/// The slider of a row: the thumb as a fraction of its range, the range, and its `on_change`.
fn slider(row: &VNode) -> (f32, f32, f32, &UiAction) {
    let VNodeKind::Progress {
        value,
        slider: Some(spec),
        ..
    } = controls(row).1.kind()
    else {
        panic!("a slider: {row:?}")
    };
    (
        value.value(),
        spec.range().min(),
        spec.range().max(),
        spec.on_change().expect("on_change"),
    )
}

fn slider_call(row: &VNode) -> &ScriptCall {
    let (.., UiAction::ScriptCall(call)) = slider(row) else {
        panic!("a script call")
    };
    call
}

fn classes(node: &VNode) -> String {
    format!("{:?}", node.class_names())
}

fn texts(node: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(node, &mut texts);
    texts
}

/// Calls what the slider of `row` calls, as a drag to `value` would.
fn drag(module: &mut dyn AnyModulePort, row: &VNode, value: f64) {
    let call = slider_call(row);
    let ctx = ScriptCtx::slider(&MonitorId::new("DP-1"), value, "drag");
    module
        .call_function_with_args(call.function(), &ScriptArgs::new(ctx, call.bound()))
        .unwrap();
}

fn row(tree: &VNode, index: usize) -> &VNode {
    tree.children().get(index).expect("a section")
}

#[test]
fn test_the_default_sections_show_in_order_when_every_source_is_there() {
    for engine in ENGINES {
        let tree = render(engine, ModuleOptions::default(), EVERYTHING);
        assert_eq!(
            shown(&tree),
            [
                "calendar",
                "mpris_card",
                "volume",
                "brightness",
                "metrics_card",
                "notifications_list"
            ],
            "{engine}"
        );
    }
}

#[test]
fn test_sections_show_in_the_order_the_option_lists_them() {
    for engine in ENGINES {
        let options = listed(&[
            "notifications",
            "calendar",
            "brightness",
            "volume",
            "system",
            "media",
        ]);
        let tree = render(engine, options, EVERYTHING);
        assert_eq!(
            shown(&tree),
            [
                "notifications_list",
                "calendar",
                "brightness",
                "volume",
                "metrics_card",
                "mpris_card"
            ],
            "{engine}"
        );
    }
}

/// Each section that can hide, with every source but its own.
const WITHOUT_ITS_SOURCE: [(&str, Sources); 4] = [
    (
        "media",
        Sources {
            player: None,
            ..EVERYTHING
        },
    ),
    (
        "volume",
        Sources {
            sink: None,
            ..EVERYTHING
        },
    ),
    (
        "brightness",
        Sources {
            backlight: None,
            ..EVERYTHING
        },
    ),
    (
        "notifications",
        Sources {
            service: None,
            ..EVERYTHING
        },
    ),
];

#[test]
fn test_a_section_is_absent_without_its_source_and_present_with_it() {
    for engine in ENGINES {
        for (section, without) in WITHOUT_ITS_SOURCE {
            let only = listed(&[section]);
            let hidden = render(engine, only.clone(), without);
            assert!(hidden.children().is_empty(), "{engine} {section}");
            let there = render(engine, only, EVERYTHING);
            assert_eq!(there.children().len(), 1, "{engine} {section}");
        }
    }
}

#[test]
fn test_system_and_calendar_show_with_no_source_at_all() {
    for engine in ENGINES {
        let tree = render(engine, ModuleOptions::default(), NOTHING);
        assert_eq!(shown(&tree), ["calendar", "metrics_card"], "{engine}");
    }
}

#[test]
fn test_the_volume_section_needs_an_available_server_and_a_sink() {
    for engine in ENGINES {
        let hub = SignalHub::new(Config::default());
        hub.audio_tx()
            .send(AudioState::connected(None, None))
            .unwrap();
        let module = panel(engine, listed(&["volume"]), &hub);
        assert!(
            render_on(module.as_ref(), "DP-1").children().is_empty(),
            "{engine}"
        );
    }
}

#[test]
fn test_the_brightness_section_is_per_monitor() {
    for engine in ENGINES {
        let module = panel(engine, listed(&["brightness"]), &hub_with(EVERYTHING));
        assert!(
            render_on(module.as_ref(), "HDMI-1").children().is_empty(),
            "{engine}"
        );
    }
}

#[test]
fn test_only_the_signals_of_listed_sections_are_subscribed() {
    let cases: [(&[&str], &[SignalKind]); 4] = [
        (&["system", "calendar"], &[]),
        (&["volume"], &[SignalKind::Audio]),
        (&["notifications"], &[SignalKind::Notifications]),
        (
            &["brightness", "media"],
            &[SignalKind::Brightness, SignalKind::Mpris],
        ),
    ];
    for engine in ENGINES {
        for (names, expected) in cases {
            let env = get_test_env();
            let module = init_builtin(&env, ("quick_actions", engine), listed(names));
            let mut subscribed = module.subscriptions().to_vec();
            subscribed.sort_by_key(|kind| format!("{kind:?}"));
            assert_eq!(subscribed, expected, "{engine} {names:?}");
        }
    }
}

/// The sections shown and the warnings logged while `engine` initialises with `options`.
fn warned(engine: &str, options: &ModuleOptions) -> (Vec<String>, String) {
    let mut module = None;
    let logs = cranky_test_utils::capture_logs(|| {
        module = Some(panel(engine, options.clone(), &hub_with(EVERYTHING)));
    });
    (shown(&render_on(module.unwrap().as_ref(), "DP-1")), logs)
}

#[test]
fn test_bad_sections_values_warn_once_and_recover() {
    let repeated = sections(&[text("calendar"), text("calendar")]);
    let unknown = sections(&[text("toasts"), text("calendar")]);
    let not_text = sections(&[DynamicValue::Bool(true), text("calendar")]);
    for engine in ENGINES {
        for (options, warning) in [
            (&repeated, "repeated section calendar"),
            (&unknown, "unknown section toasts"),
            (&not_text, "unknown section true"),
        ] {
            let (names, logs) = warned(engine, options);
            assert_eq!(names, ["calendar"], "{engine} {warning}");
            assert_eq!(logs.matches(warning).count(), 1, "{engine}: {logs}");
        }
        let options = ModuleOptions::new(HashMap::from([("sections".to_string(), text("media"))]));
        let (names, logs) = warned(engine, &options);
        assert_eq!(names.len(), 6, "{engine}");
        assert_eq!(logs.matches("is not a list").count(), 1, "{engine}: {logs}");
    }
}

#[test]
fn test_an_empty_sections_list_draws_an_empty_root() {
    for engine in ENGINES {
        let tree = render(engine, listed(&[]), EVERYTHING);
        assert!(tree.children().is_empty(), "{engine}");
        assert!(classes(&tree).contains("root"), "{engine}");
    }
}

#[test]
fn test_each_embed_is_named_and_the_calendar_is_full_size() {
    for engine in ENGINES {
        let found = embeds(&render(engine, ModuleOptions::default(), EVERYTHING));
        for (name, instance, options) in &found {
            assert_eq!(
                instance.as_deref(),
                Some("quick_actions"),
                "{engine} {name}"
            );
            let size = options.get("size").and_then(DynamicValue::as_str);
            assert!(
                options.get("host").is_none() && options.get("time_format").is_none(),
                "{engine} {name}: the list is on a surface and keeps its own time format"
            );
            assert_eq!(
                size,
                (name == "calendar").then_some("full"),
                "{engine} {name}"
            );
        }
        assert_eq!(found.len(), 4, "{engine}");
    }
}

#[test]
fn test_the_volume_glyph_follows_the_level_and_mute() {
    let cases = [
        (0, Mute::Unmuted, "󰕿"),
        (33, Mute::Unmuted, "󰕿"),
        (34, Mute::Unmuted, "󰖀"),
        (66, Mute::Unmuted, "󰖀"),
        (67, Mute::Unmuted, "󰕾"),
        (130, Mute::Unmuted, "󰕾"),
        (50, Mute::Muted, "󰖁"),
    ];
    for engine in ENGINES {
        for (volume, muted, glyph) in cases {
            let sources = Sources {
                sink: Some((volume, muted)),
                ..NOTHING
            };
            let tree = render(engine, listed(&["volume"]), sources);
            let value = match muted {
                Mute::Muted => "off".to_string(),
                Mute::Unmuted => volume.to_string(),
            };
            assert_eq!(texts(row(&tree, 0)), ["VOLUME", &value, glyph], "{engine}");
        }
    }
}

#[test]
fn test_a_muted_sink_has_the_class_and_130_puts_the_thumb_at_100() {
    for engine in ENGINES {
        let sources = Sources {
            sink: Some((130, Mute::Muted)),
            ..NOTHING
        };
        let tree = render(engine, listed(&["volume"]), sources);
        let (value, min, max, _) = slider(row(&tree, 0));
        assert_eq!((value, min, max), (1.0, 0.0, 100.0), "{engine}");
        let icon = controls(row(&tree, 0)).0;
        assert!(classes(icon).contains("muted"), "{engine}");

        let unmuted = render(engine, listed(&["volume"]), EVERYTHING);
        let icon = controls(row(&unmuted, 0)).0;
        assert!(!classes(icon).contains("muted"), "{engine}");
    }
}

#[test]
fn test_the_volume_row_sends_the_volume_and_the_mute_toggle() {
    for engine in ENGINES {
        let mut module = panel(engine, listed(&["volume"]), &hub_with(EVERYTHING));
        let tree = render_on(module.as_ref(), "DP-1");
        drag(module.as_mut(), row(&tree, 0), 40.0);
        let icon = controls(row(&tree, 0)).0;
        let Some(UiAction::ScriptCall(toggle)) = icon
            .on_click()
            .and_then(|click| click.get(PointerButton::Left))
        else {
            panic!("{engine}: the icon has no click")
        };
        let ctx = ScriptCtx::click(Some(&MonitorId::new("DP-1")));
        module
            .call_function_with_args(toggle.function(), &ScriptArgs::new(ctx, toggle.bound()))
            .unwrap();
        assert_eq!(
            module.take_audio_requests(),
            [
                AudioRequest::new(AudioTarget::Sink, AudioChange::SetVolume(40)),
                AudioRequest::new(AudioTarget::Sink, AudioChange::ToggleMute),
            ],
            "{engine}"
        );
    }
}

#[test]
fn test_the_brightness_row_sets_the_monitor_it_is_on() {
    for engine in ENGINES {
        let mut module = panel(engine, listed(&["brightness"]), &hub_with(EVERYTHING));
        let tree = render_on(module.as_ref(), "DP-1");
        let (value, min, max, _) = slider(row(&tree, 0));
        assert_eq!((min, max), (1.0, 100.0), "{engine}");
        assert!((value - 39.0 / 99.0).abs() < 0.001, "{engine}: {value}");
        assert_eq!(texts(row(&tree, 0)), ["BRIGHTNESS", "40", "󰃟"], "{engine}");
        drag(module.as_mut(), row(&tree, 0), 70.0);
        let requests: Vec<_> = module
            .take_brightness_requests()
            .iter()
            .map(|request| (request.monitor().to_string(), request.change()))
            .collect();
        assert_eq!(
            requests,
            [("DP-1".to_string(), BrightnessChange::Set(70))],
            "{engine}"
        );
    }
}

/// The `limit` the panel hands its list under `options`, and what was logged.
fn list_limit(engine: &str, options: &ModuleOptions) -> (Option<f64>, String) {
    let mut found = Vec::new();
    let logs = cranky_test_utils::capture_logs(|| {
        found = embeds(&render(engine, options.clone(), EVERYTHING));
    });
    let limit = found
        .iter()
        .find(|(name, ..)| name == "notifications_list")
        .and_then(|(.., options)| match options.get("limit") {
            Some(DynamicValue::Number(limit)) => Some(*limit),
            _ => None,
        });
    (limit, logs)
}

fn limited(value: DynamicValue) -> ModuleOptions {
    ModuleOptions::new(HashMap::from([("notifications_limit".to_string(), value)]))
}

#[test]
fn test_the_list_shows_three_entries_or_what_notifications_limit_says() {
    for engine in ENGINES {
        let (limit, logs) = list_limit(engine, &ModuleOptions::default());
        assert_eq!(limit, Some(3.0), "{engine}");
        assert!(!logs.contains("notifications_limit"), "{engine}: {logs}");
        let (limit, _) = list_limit(engine, &limited(DynamicValue::Number(7.0)));
        assert_eq!(limit, Some(7.0), "{engine}");
    }
}

#[test]
fn test_a_bad_notifications_limit_warns_once_and_keeps_three() {
    for engine in ENGINES {
        for bad in [
            DynamicValue::Number(0.0),
            DynamicValue::Number(2.5),
            text("all"),
        ] {
            let (limit, logs) = list_limit(engine, &limited(bad.clone()));
            assert_eq!(limit, Some(3.0), "{engine} {bad:?}");
            let warnings = logs.matches("option notifications_limit").count();
            assert_eq!(warnings, 1, "{engine} {bad:?}: {logs}");
        }
    }
}
