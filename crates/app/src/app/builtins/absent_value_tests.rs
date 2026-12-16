//! Tests of the built-in widgets that read a signal with absent values: a missing track name,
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
fn test_mpris_widget_renders_without_a_track_name_or_artist() {
    for engine in ["lua", "rhai"] {
        let texts = rendered_texts_after(&hub_with_player(None, None), ("mpris", engine));
        assert!(
            texts.contains(&"Unknown".to_string()),
            "{engine}: {texts:?}"
        );

        let texts = rendered_texts_after(&hub_with_player(Some("Song"), None), ("mpris", engine));
        assert!(texts.contains(&"Song".to_string()), "{engine}: {texts:?}");

        let texts = rendered_texts_after(&hub_with_player(None, Some("Band")), ("mpris", engine));
        assert!(
            texts.contains(&"Band — Unknown".to_string()),
            "{engine}: {texts:?}"
        );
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
fn test_systray_widget_labels_an_untitled_item_without_an_id() {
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

/// A widget refreshed from a hub with no data renders the empty state, and one that had data
/// goes back to it: the Lua and the Rhai script render the same tree both ways.
#[test]
fn test_a_missing_signal_resets_the_widget_to_the_empty_state_in_both_engines() {
    let empty = SignalHub::new(Config::default());
    let widgets: [(&str, SignalHub); 4] = [
        ("battery", hub_with_battery()),
        ("brightness", hub_with_brightness()),
        ("metrics_popup", hub_with_metrics()),
        ("metrics", hub_with_metrics()),
    ];
    for (name, filled) in &widgets {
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
fn test_a_widget_with_data_renders_differently_from_one_without() {
    let empty = SignalHub::new(Config::default());
    for (name, filled) in [
        ("battery", hub_with_battery()),
        ("brightness", hub_with_brightness()),
        ("metrics_popup", hub_with_metrics()),
        ("metrics", hub_with_metrics()),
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

/// A refresh that publishes none of a widget's signals leaves it empty, and both engines render
/// the same tree.
#[test]
fn test_a_refresh_that_publishes_no_signal_leaves_the_widget_empty_in_both_engines() {
    let empty = SignalHub::new(Config::default());
    let widgets: [(&str, SignalHub); 4] = [
        ("battery", hub_with_battery()),
        ("brightness", hub_with_brightness()),
        ("metrics_popup", hub_with_metrics()),
        ("metrics", hub_with_metrics()),
    ];
    for (name, filled) in &widgets {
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
