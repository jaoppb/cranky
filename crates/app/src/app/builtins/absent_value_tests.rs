//! Tests of the built-in modules that read a signal with absent values: a missing track name,
//! artist or item id.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_primitives::ModuleOptions;

/// Every text the built-in `name` of `engine` renders after a refresh with `hub`.
fn rendered_texts_after(hub: &SignalHub, (name, engine): (&str, &str)) -> Vec<String> {
    let env = get_test_env();
    let mut module = init_builtin(&env, (name, engine), ModuleOptions::default());
    let signals = module.subscriptions().to_vec();
    module.refresh(hub, &signals);
    let mut texts = Vec::new();
    collect_texts(&render_on(module.as_ref(), "DP-1"), &mut texts);
    texts
}

/// A hub whose one MPRIS player has a track name and artist only where `track` and `artist` are
/// set.
fn hub_with_player(track: Option<&str>, artist: Option<&str>) -> SignalHub {
    use cranky_events::state::mpris::{
        MprisState, PlayerName, PlayerState, TrackArtist, TrackName,
    };
    let mut player = PlayerState::new(PlayerName::new("player"));
    player.set_track_name(track.map(TrackName::new));
    player.set_artist(artist.map(TrackArtist::new));
    let hub = SignalHub::new(Config::default());
    hub.mpris_tx()
        .send(MprisState::new(
            None,
            std::collections::HashMap::from([("player".to_string(), player)]),
        ))
        .unwrap();
    hub
}

#[test]
fn test_mpris_module_renders_without_a_track_name_or_artist() {
    for engine in ["lua", "rhai"] {
        let texts = rendered_texts_after(&hub_with_player(None, None), ("mpris", engine));
        assert!(
            texts.contains(&"unknown track".to_string()),
            "{engine}: {texts:?}"
        );

        let texts = rendered_texts_after(&hub_with_player(Some("Song"), None), ("mpris", engine));
        assert!(texts.contains(&"Song".to_string()), "{engine}: {texts:?}");

        let texts = rendered_texts_after(&hub_with_player(None, Some("Band")), ("mpris", engine));
        assert!(
            texts.contains(&"Band — unknown track".to_string()),
            "{engine}: {texts:?}"
        );
    }
}

#[test]
fn test_mpris_card_module_renders_an_empty_root_without_a_player() {
    let hub = SignalHub::new(Config::default());
    for engine in ["lua", "rhai"] {
        let env = get_test_env();
        let mut module = init_builtin(&env, ("mpris_card", engine), ModuleOptions::default());
        let signals = module.subscriptions().to_vec();
        module.refresh(&hub, &signals);
        let root = render_on(module.as_ref(), "DP-1");
        assert!(root.children().is_empty(), "{engine}: {root:?}");
        let classes = format!("{:?}", root.class_names());
        assert!(classes.contains("root"), "{engine}: {classes}");
    }
}

#[test]
fn test_quick_actions_with_only_media_and_no_player_renders_an_empty_root() {
    let hub = SignalHub::new(Config::default());
    let options = ModuleOptions::new(std::collections::HashMap::from([(
        "sections".to_string(),
        cranky_primitives::DynamicValue::Array(vec![cranky_primitives::DynamicValue::String(
            "media".to_string(),
        )]),
    )]));
    for engine in ["lua", "rhai"] {
        let env = get_test_env();
        let mut module = init_builtin(&env, ("quick_actions", engine), options.clone());
        let signals = module.subscriptions().to_vec();
        module.refresh(&hub, &signals);
        let root = render_on(module.as_ref(), "DP-1");
        assert!(root.children().is_empty(), "{engine}: {root:?}");
        let classes = format!("{:?}", root.class_names());
        assert!(classes.contains("root"), "{engine}: {classes}");
    }
}

#[test]
fn test_mpris_card_module_renders_without_a_track_name_or_artist() {
    for engine in ["lua", "rhai"] {
        let texts = rendered_texts_after(&hub_with_player(None, None), ("mpris_card", engine));
        for fact in ["unknown track", "unknown artist"] {
            assert!(texts.iter().any(|text| text == fact), "{engine}: {texts:?}");
        }
    }
}

/// A hub with one tray item titled `title` and without an item id, or with `item_id` when set.
fn hub_with_tray_item(title: &str, item_id: Option<&str>) -> SignalHub {
    use cranky_events::state::systray::{
        CreateSystrayItemCommand, Destination, ItemId, ObjectPath, SystrayAddress, SystrayItem,
        SystrayItemParams, SystrayState, Title,
    };
    let address = SystrayAddress::new(Destination::new(":1.1"), ObjectPath::new("/item"));
    let command = CreateSystrayItemCommand::new(SystrayItemParams::new(
        address.id(),
        address,
        Title::new(title),
    ))
    .with_item_id(item_id.map(ItemId::new));
    let item = SystrayItem::new(command);
    let hub = SignalHub::new(Config::default());
    let items = std::collections::BTreeMap::from([(item.id().clone(), item)]);
    hub.systray_tx().send(SystrayState::new(items)).unwrap();
    hub
}

#[test]
fn test_systray_module_labels_an_untitled_item_without_an_id() {
    for engine in ["lua", "rhai"] {
        let texts = rendered_texts_after(&hub_with_tray_item("", None), ("systray", engine));
        assert!(texts.contains(&"app".to_string()), "{engine}: {texts:?}");

        let texts = rendered_texts_after(&hub_with_tray_item("", Some("id")), ("systray", engine));
        assert!(texts.contains(&"id".to_string()), "{engine}: {texts:?}");
    }
}

/// The tag and classes of `node` and of everything under it, ignoring node ids.
fn shape(node: &cranky_render::vdom::domain::VNode) -> String {
    let kids: Vec<_> = node.children().iter().map(shape).collect();
    format!("{:?}.{:?}.{kids:?}", node.tag(), node.class_names())
}

/// The shape and the texts of what the built-in `name` of `engine` renders on `DP-1` after a
/// refresh with each hub of `hubs` in turn.
fn tree_after(hubs: &[&SignalHub], (name, engine): (&str, &str)) -> (String, Vec<String>) {
    let env = get_test_env();
    let mut module = init_builtin(&env, (name, engine), ModuleOptions::default());
    let signals = module.subscriptions().to_vec();
    for hub in hubs {
        module.refresh(hub, &signals);
    }
    let tree = render_on(module.as_ref(), "DP-1");
    let mut texts = Vec::new();
    collect_texts(&tree, &mut texts);
    (shape(&tree), texts)
}

/// A hub whose battery holds one battery at 55 %.
fn hub_with_battery() -> SignalHub {
    use cranky_events::state::battery::{BatteryDevice, BatteryReading, BatteryState, ChargeState};
    let reading = BatteryReading::new(55.0, ChargeState::Discharging);
    let device = BatteryDevice::new("battery_BAT0", reading.clone());
    let hub = SignalHub::new(Config::default());
    hub.battery_tx()
        .send(BatteryState::new(reading, vec![device]))
        .unwrap();
    hub
}

/// A hub whose brightness holds one monitor at 40 %.
fn hub_with_brightness() -> SignalHub {
    use cranky_events::state::brightness::{BrightnessState, MonitorBrightness};
    let map = std::collections::BTreeMap::from([(
        "DP-1".to_string(),
        MonitorBrightness::new(40, "DP-1_bl".to_string()),
    )]);
    let hub = SignalHub::new(Config::default());
    hub.brightness_tx().send(BrightnessState::new(map)).unwrap();
    hub
}

/// A hub whose default output is at 40 %.
fn hub_with_audio() -> SignalHub {
    use cranky_events::state::audio::{AudioDevice, AudioState, Mute};
    let sink = AudioDevice::new(("alsa".into(), "Speakers".into()), 40, Mute::Unmuted);
    let hub = SignalHub::new(Config::default());
    hub.audio_tx()
        .send(AudioState::connected(Some(sink), None))
        .unwrap();
    hub
}

/// A hub whose metrics are a sample at 50 % CPU with no processes.
fn hub_with_metrics() -> SignalHub {
    use cranky_events::state::metrics::MetricsState;
    let mut json = serde_json::to_value(MetricsState::default()).unwrap();
    json["cpu_usage"] = serde_json::json!(50.0);
    let hub = SignalHub::new(Config::default());
    hub.metrics_tx()
        .send(serde_json::from_value(json).unwrap())
        .unwrap();
    hub
}

/// A module refreshed from a hub with no data renders the empty state, and one that had data
/// goes back to it: the Lua and the Rhai script render the same tree both ways.
#[test]
fn test_a_missing_signal_resets_the_module_to_the_empty_state_in_both_engines() {
    let empty = SignalHub::new(Config::default());
    let modules: [(&str, SignalHub); 6] = [
        ("battery", hub_with_battery()),
        ("brightness", hub_with_brightness()),
        ("metrics_popup", hub_with_metrics()),
        ("metrics", hub_with_metrics()),
        ("metrics_card", hub_with_metrics()),
        ("volume", hub_with_audio()),
    ];
    for (name, filled) in &modules {
        let fresh_lua = tree_after(&[&empty], (name, "lua"));
        let fresh_rhai = tree_after(&[&empty], (name, "rhai"));
        assert_eq!(fresh_lua, fresh_rhai, "{name}: empty hub");

        let reset_lua = tree_after(&[filled, &empty], (name, "lua"));
        let reset_rhai = tree_after(&[filled, &empty], (name, "rhai"));
        assert_eq!(reset_lua, fresh_lua, "{name}: lua after data then none");
        assert_eq!(reset_rhai, fresh_rhai, "{name}: rhai after data then none");
    }
}

/// A snapshot with data does render something, so the reset test above compares real trees.
#[test]
fn test_a_module_with_data_renders_differently_from_one_without() {
    let empty = SignalHub::new(Config::default());
    for (name, filled) in [
        ("battery", hub_with_battery()),
        ("brightness", hub_with_brightness()),
        ("metrics_popup", hub_with_metrics()),
        ("metrics", hub_with_metrics()),
        ("metrics_card", hub_with_metrics()),
        ("volume", hub_with_audio()),
    ] {
        for engine in ["lua", "rhai"] {
            assert_ne!(
                tree_after(&[&filled], (name, engine)),
                tree_after(&[&empty], (name, engine)),
                "{name} {engine}"
            );
        }
    }
}

/// The popup of a snapshot with no processes shows the same rows in both engines.
#[test]
fn test_metrics_popup_without_processes_renders_the_same_in_both_engines() {
    let hub = hub_with_metrics();
    assert_eq!(
        tree_after(&[&hub], ("metrics_popup", "lua")),
        tree_after(&[&hub], ("metrics_popup", "rhai"))
    );
}

/// The shape and texts of the built-in `name` of `engine` after a refresh of `hub` that
/// publishes none of its signals.
fn tree_after_unpublished_refresh(
    hub: &SignalHub,
    (name, engine): (&str, &str),
) -> (String, Vec<String>) {
    let env = get_test_env();
    let mut module = init_builtin(&env, (name, engine), ModuleOptions::default());
    module.refresh(hub, &[]);
    let tree = render_on(module.as_ref(), "DP-1");
    let mut texts = Vec::new();
    collect_texts(&tree, &mut texts);
    (shape(&tree), texts)
}

/// A refresh that publishes none of a module's signals leaves it empty, and both engines render
/// the same tree.
#[test]
fn test_a_refresh_that_publishes_no_signal_leaves_the_module_empty_in_both_engines() {
    let empty = SignalHub::new(Config::default());
    let modules: [(&str, SignalHub); 6] = [
        ("battery", hub_with_battery()),
        ("brightness", hub_with_brightness()),
        ("metrics_popup", hub_with_metrics()),
        ("metrics", hub_with_metrics()),
        ("metrics_card", hub_with_metrics()),
        ("volume", hub_with_audio()),
    ];
    for (name, filled) in &modules {
        let lua = tree_after_unpublished_refresh(filled, (name, "lua"));
        let rhai = tree_after_unpublished_refresh(filled, (name, "rhai"));
        assert_eq!(lua, rhai, "{name}");
        assert_eq!(
            lua,
            tree_after_unpublished_refresh(&empty, (name, "lua")),
            "{name}"
        );
    }
}

/// The script lines of `engine` that drop `signal` from the `signals` the module reads: the
/// `absent` function removes the signal, the `unit` function leaves a unit (nil) value in its place.
fn probe_functions(engine: &str, signal: &str) -> String {
    if engine == "lua" {
        return format!(
            "\nfunction absent(_) signals.{signal} = nil end\n\
             function unit(_) signals.{signal} = nil end\n"
        );
    }
    format!(
        "\nfn absent(ctx) {{ signals.remove(\"{signal}\"); }}\n\
         fn unit(ctx) {{ signals.{signal} = (); }}\n"
    )
}

/// The shape and texts of the module `name` of `engine`, a copy of the built-in script with the
/// probe functions added: it is refreshed from `hub` when `hub` is set, then `step` is called (if
/// any) and the module refreshes without a signal published, then it is rendered.
fn probed_tree(
    (name, signal, engine): (&str, &str, &str),
    hub: Option<&SignalHub>,
    step: Option<&str>,
) -> (String, Vec<String>) {
    let env = get_test_env();
    let source = cranky_embedded::modules::source(name, engine).unwrap();
    let dir = env.config_dir().as_path().join("modules");
    std::fs::create_dir_all(&dir).unwrap();
    let probed = format!("{source}{}", probe_functions(engine, signal));
    std::fs::write(dir.join(format!("{name}.{engine}")), probed).unwrap();
    let mut module = init_builtin(&env, (name, engine), ModuleOptions::default());
    if let Some(hub) = hub {
        let signals = module.subscriptions().to_vec();
        module.refresh(hub, &signals);
    }
    if let Some(function) = step {
        use cranky_module_runtime::ports::{ScriptArgs, ScriptCtx};
        let args = ScriptArgs::new(ScriptCtx::click(None), &[]);
        let name = cranky_primitives::FunctionName::new(function);
        module.call_function_with_args(&name, &args).unwrap();
        module.refresh(&SignalHub::new(Config::default()), &[]);
    }
    let tree = render_on(module.as_ref(), "DP-1");
    let mut texts = Vec::new();
    collect_texts(&tree, &mut texts);
    (shape(&tree), texts)
}

/// Asserts the module `key` of one engine renders its empty state after `filled` and then a loss
/// of its signal, absent or unit.
fn assert_resets_after_losing_signal(key: (&str, &str, &str), filled: &SignalHub) {
    let initial = probed_tree(key, None, None);
    let with_data = probed_tree(key, Some(filled), None);
    assert_ne!(with_data, initial, "{key:?}: data renders");
    for step in ["absent", "unit"] {
        let after = probed_tree(key, Some(filled), Some(step));
        assert_eq!(after, initial, "{key:?} after {step}");
    }
}

/// A module that saw data and then loses its signal, absent or unit, renders what it did before
/// any data, in both engines: the Rhai modules used to keep the previous value.
#[test]
fn test_a_signal_that_goes_absent_after_data_resets_the_module_in_both_engines() {
    let modules: [(&str, &str, SignalHub); 6] = [
        ("battery", "battery", hub_with_battery()),
        ("metrics_card", "metrics", hub_with_metrics()),
        ("brightness", "brightness", hub_with_brightness()),
        ("metrics_popup", "metrics", hub_with_metrics()),
        ("metrics", "metrics", hub_with_metrics()),
        ("volume", "audio", hub_with_audio()),
    ];
    for (name, signal, filled) in &modules {
        for engine in ["lua", "rhai"] {
            assert_resets_after_losing_signal((name, signal, engine), filled);
        }
    }
}
