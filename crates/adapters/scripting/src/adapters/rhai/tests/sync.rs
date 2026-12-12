//! What a Rhai module's `refresh` publishes: the time and metrics signals, and the `signals`, `sys`
//! and `cranky` maps it updates without dropping what the script added.
use super::support::{init_module, rendered_text};
use cranky_config::domain::Config;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::AnyModulePort;

#[test]
fn test_rhai_refresh_publishes_time_and_metrics_only_when_changed() {
    let mut module = init_module(
        "signals",
        r"fn render(monitor) { ui.text(`${type_of(signals.time)}|${type_of(signals.metrics)}|${type_of(signals.mpris)}`) }",
    );
    let hub = SignalHub::new(Config::default());
    module.refresh(&hub, &[SignalKind::Mpris]);
    assert_eq!(rendered_text(&module, "DP-1"), "()|()|map");
    module.refresh(&hub, &[SignalKind::Time, SignalKind::Metrics]);
    assert_eq!(rendered_text(&module, "DP-1"), "map|map|map");
}

#[test]
fn test_rhai_refresh_keeps_what_the_script_added_to_signals_and_sys() {
    let mut module = init_module(
        "kept",
        r#"signals.custom = "kept"; sys.monitors.extra = 5;
           fn render(monitor) { ui.text(`${signals.custom}|${sys.monitors.extra}|${cranky.sys.monitors.extra}|${cranky.signals.custom}|${type_of(cranky.signals.time)}`) }"#,
    );
    module.refresh(&SignalHub::new(Config::default()), &[SignalKind::Time]);
    assert_eq!(rendered_text(&module, "DP-1"), "kept|5|5|kept|map");
}

#[test]
fn test_rhai_refresh_without_a_cranky_map_still_publishes_and_refreshes() {
    let mut module = init_module(
        "no_cranky",
        r#"cranky = 0; let refreshed = "no";
           fn refresh() { refreshed = "yes"; }
           fn render(monitor) { ui.text(`${type_of(cranky)}|${type_of(signals.time)}|${refreshed}`) }"#,
    );
    module.refresh(&SignalHub::new(Config::default()), &[SignalKind::Time]);
    assert_eq!(rendered_text(&module, "DP-1"), "i64|map|yes");
}

#[test]
fn test_rhai_refresh_sees_the_signals_and_sys_mirrored_into_cranky() {
    let mut module = init_module(
        "mirrored",
        r#"let seen = "none";
           fn refresh() { seen = `${type_of(cranky.signals.time)}|${type_of(cranky.sys.monitors._list)}`; }
           fn render(monitor) { ui.text(seen) }"#,
    );
    module.refresh(&SignalHub::new(Config::default()), &[SignalKind::Time]);
    assert_eq!(rendered_text(&module, "DP-1"), "map|array");
}

#[test]
fn test_rhai_refresh_publishes_none_as_unit_so_fallbacks_apply() {
    use cranky_events::state::mpris::{MprisState, PlayerName, PlayerState};
    let mut module = init_module(
        "bare",
        r#"fn render(monitor) {
               let player = signals.mpris.players.bare;
               ui.text(`${type_of(player.track_name)}|${player.track_name ?? "Unknown"}|${type_of(signals.mpris.active_player)}`)
           }"#,
    );
    let hub = SignalHub::new(Config::default());
    let player = PlayerState::new(PlayerName::new("bare"));
    hub.mpris_tx()
        .send(MprisState::new(
            None,
            std::collections::HashMap::from([("bare".to_string(), player)]),
        ))
        .unwrap();
    module.refresh(&hub, &[SignalKind::Mpris]);
    assert_eq!(rendered_text(&module, "DP-1"), "()|Unknown|()");
}

#[test]
fn test_rhai_refresh_publishes_the_systray_items_as_an_array() {
    use cranky_events::state::systray::{
        CreateSystrayItemCommand, Destination, ObjectPath, SystrayAddress, SystrayItem,
        SystrayItemParams, SystrayState, Title,
    };
    let mut module = init_module(
        "tray",
        r"fn render(monitor) { ui.text(`${type_of(signals.systray)}|${signals.systray.len()}|${signals.systray[0].title}`) }",
    );
    let address = SystrayAddress::new(Destination::new(":1.1"), ObjectPath::new("/item"));
    let command = CreateSystrayItemCommand::new(SystrayItemParams::new(
        address.id(),
        address,
        Title::new("Chat"),
    ));
    let item = SystrayItem::new(command);
    let hub = SignalHub::new(Config::default());
    let items = std::collections::BTreeMap::from([(item.id().clone(), item)]);
    hub.systray_tx().send(SystrayState::new(items)).unwrap();
    module.refresh(&hub, &[SignalKind::Systray]);
    assert_eq!(rendered_text(&module, "DP-1"), "array|1|Chat");
}
