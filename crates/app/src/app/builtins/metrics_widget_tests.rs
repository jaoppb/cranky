//! Tests of the built-in metrics widget, each one run against both the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::{collect_texts, find_builtin, get_test_env, init_builtin, render_on};
use cranky_config::domain::Config;
use cranky_config::domain::MetricsConfig;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::metrics::{
    DiskMetric, DiskName, DiskSpace, MemoryBytes, MetricsState, MountPoint, NetworkSpeed,
};
use cranky_primitives::ModuleOptions;
use cranky_render::vdom::domain::{NodeTag, VNode, VNodeKind};

/// What one item of the widget shows after its label.
#[derive(Debug, PartialEq)]
enum Shown {
    Text(String),
    /// The fill of a progress bar, from 0 to 1.
    Bar(f32),
}

/// The `[metrics]` table read from `json`.
fn config(json: serde_json::Value) -> MetricsConfig {
    serde_json::from_value(json).unwrap()
}

/// The label and value of every item the built-in metrics widget of `engine` renders for
/// `state`, in order.
fn items_for(engine: &str, state: MetricsState) -> Vec<(String, Shown)> {
    let env = get_test_env();
    let mut module = init_builtin(&env, ("metrics", engine), ModuleOptions::default());
    let hub = SignalHub::new(Config::default());
    hub.metrics_tx().send(state).unwrap();
    module.refresh(&hub, &[SignalKind::Metrics]);
    let root = render_on(module.as_ref(), "DP-1");
    root.children().iter().map(item).collect()
}

/// The label and value of one item: a label text followed by a text or a progress bar.
fn item(node: &VNode) -> (String, Shown) {
    let [label, value] = node.children() else {
        panic!("an item with a label and a value: {node:?}")
    };
    let VNodeKind::Text { text } = label.kind() else {
        panic!("a label: {label:?}")
    };
    let shown = match value.kind() {
        VNodeKind::Text { text } => Shown::Text(text.as_str().to_string()),
        VNodeKind::Progress { value, .. } => Shown::Bar(value.value()),
        other => panic!("a text or a progress bar: {other:?}"),
    };
    (text.as_str().to_string(), shown)
}

/// What the item labelled `label` shows, if the widget renders one.
fn shown<'items>(items: &'items [(String, Shown)], label: &str) -> Option<&'items Shown> {
    items
        .iter()
        .find(|(item_label, _)| item_label == label)
        .map(|(_, value)| value)
}

/// The text `text` as the widget shows it.
fn text(text: &str) -> Shown {
    Shown::Text(text.to_string())
}

#[test]
fn test_network_shows_rates_per_second_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let state = MetricsState::default()
            .with_network_rx(NetworkSpeed::new(1536))
            .with_network_tx(NetworkSpeed::new(200))
            .with_config(config(
                serde_json::json!({ "cpu": "disabled", "network": "tx_rx" }),
            ));
        let items = items_for(engine, state);
        let expected = text("▼1.5 KB/s ▲200.0 B/s");
        assert_eq!(shown(&items, "NET"), Some(&expected), "{engine}");
    }
}

/// A disk `name` mounted on `mount`, with `used` of 1000 bytes used.
fn disk(name: &str, mount: &str, used: u64) -> DiskMetric {
    let space = DiskSpace::new(
        MemoryBytes::new(1000),
        MemoryBytes::new(1000_u64.saturating_sub(used)),
        MemoryBytes::new(used),
    );
    DiskMetric::new(DiskName::new(name), MountPoint::new(mount), space)
}

/// The items of `engine` for `/boot` listed before `/` and `/home`, with `[metrics]` set from
/// `json`.
fn disk_items(engine: &str, json: serde_json::Value) -> Vec<(String, Shown)> {
    let state = MetricsState::default()
        .with_disks(vec![
            disk("sda1", "/boot", 100),
            disk("sda2", "/", 250),
            disk("sdb1", "/home", 900),
        ])
        .with_config(config(json));
    items_for(engine, state)
}

#[test]
fn test_disk_shows_the_configured_mount_not_the_first_disk_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let root = disk_items(engine, serde_json::json!({ "disk": "absolute" }));
        assert_eq!(shown(&root, "DSK"), Some(&text("250.0 B")), "{engine}");
        let home = serde_json::json!({ "disk": "percentual", "disk_mount": "/home" });
        let home = disk_items(engine, home);
        assert_eq!(shown(&home, "DSK"), Some(&Shown::Bar(0.9)), "{engine}");
    }
}

#[test]
fn test_disk_is_hidden_when_the_configured_mount_is_absent_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let json = serde_json::json!({ "disk": "percentual", "disk_mount": "/data" });
        assert_eq!(shown(&disk_items(engine, json), "DSK"), None, "{engine}");
    }
}

/// The items of `engine` with `used` of `total` swap bytes in use and `[metrics]` set from
/// `json`.
fn swap_items(
    engine: &str,
    (used, total): (u64, u64),
    json: serde_json::Value,
) -> Vec<(String, Shown)> {
    let state = MetricsState::default()
        .with_swap_used(MemoryBytes::new(used))
        .with_swap_total(MemoryBytes::new(total))
        .with_config(config(json));
    items_for(engine, state)
}

#[test]
fn test_swap_mirrors_ram_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let percent = swap_items(engine, (256, 1024), serde_json::json!({}));
        assert_eq!(shown(&percent, "SWP"), Some(&Shown::Bar(0.25)), "{engine}");
        let absolute = swap_items(
            engine,
            (512, 1024),
            serde_json::json!({ "swap": "absolute" }),
        );
        assert_eq!(shown(&absolute, "SWP"), Some(&text("512.0 B")), "{engine}");
    }
}

#[test]
fn test_swap_is_hidden_without_swap_or_when_disabled_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let none = swap_items(engine, (0, 0), serde_json::json!({}));
        assert_eq!(shown(&none, "SWP"), None, "{engine}");
        let disabled = swap_items(
            engine,
            (256, 1024),
            serde_json::json!({ "swap": "disabled" }),
        );
        assert_eq!(shown(&disabled, "SWP"), None, "{engine}");
        assert!(shown(&disabled, "RAM").is_some(), "{engine}");
    }
}

/// The CPU item of `engine` at `usage` over four cores, with the CPU mode set to `mode`.
fn cpu_shown(engine: &str, usage: f32, mode: &str) -> Option<Shown> {
    use cranky_events::state::metrics::CpuUsage;
    let state = MetricsState::default()
        .with_cpu_usage(CpuUsage::new(usage))
        .with_per_core(vec![CpuUsage::new(0.0); 4])
        .with_config(config(serde_json::json!({ "cpu": mode })));
    let items = items_for(engine, state);
    items
        .into_iter()
        .find(|(label, _)| label == "CPU")
        .map(|(_, value)| value)
}

#[test]
fn test_cpu_bar_spans_every_core_in_percentage_nproc_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let nproc = cpu_shown(engine, 200.0, "percentage_nproc");
        assert_eq!(nproc, Some(Shown::Bar(0.5)), "{engine}");
        let full = cpu_shown(engine, 400.0, "percentage_nproc");
        assert_eq!(full, Some(Shown::Bar(1.0)), "{engine}");
        let single = cpu_shown(engine, 50.0, "percentage_0_100");
        assert_eq!(single, Some(Shown::Bar(0.5)), "{engine}");
        assert_eq!(cpu_shown(engine, 50.0, "disabled"), None, "{engine}");
    }
}

#[test]
fn test_numbers_round_to_one_decimal_lua_and_rhai() {
    use cranky_events::state::metrics::Temperature;
    for engine in ["lua", "rhai"] {
        let state = MetricsState::default()
            .with_memory_used(MemoryBytes::new(1600))
            .with_temperature(Some(Temperature::new(45.06)))
            .with_config(config(serde_json::json!({
                "cpu": "disabled",
                "memory": "absolute",
                "temperature": "celsius",
            })));
        let items = items_for(engine, state);
        assert_eq!(shown(&items, "RAM"), Some(&text("1.6 KB")), "{engine}");
        assert_eq!(shown(&items, "TMP"), Some(&text("45.1°C")), "{engine}");
    }
}

/// Metrics at 50% CPU, 1 KiB of 2 KiB of memory used, no swap, disk or traffic, and 45 °C.
fn sample_metrics_state() -> cranky_events::state::metrics::MetricsState {
    use cranky_config::domain::{MetricsConfig, TemperatureMode};
    use cranky_events::state::metrics::{
        CpuMetrics, CpuUsage, CreateMetricsCommand, DeviceMetrics, MemoryBytes, MemoryMetrics,
        MemoryUsage, MetricsState, NetworkMetrics, NetworkSpeed, RawSensor, SystemMetrics,
        ThermalReadings,
    };
    let memory = MemoryMetrics::new(
        MemoryUsage::new(MemoryBytes::new(1024), MemoryBytes::new(2048)),
        MemoryUsage::new(MemoryBytes::new(0), MemoryBytes::new(0)),
    );
    let system = SystemMetrics::new(CpuMetrics::new(CpuUsage::new(50.0), vec![]), memory);
    let network = NetworkMetrics::new(NetworkSpeed::new(0), NetworkSpeed::new(0));
    let sensors = [RawSensor::new("k10temp Tctl", Some(45.0))];
    let thermal = ThermalReadings::from_sensors(sensors, None, &TemperatureMode::Celsius);
    let devices = DeviceMetrics::new(vec![], network, thermal);
    MetricsState::new(CreateMetricsCommand::new(
        system,
        devices,
        MetricsConfig::default(),
    ))
}

#[test]
fn test_find_module_systray_and_metrics_rhai() {
    let env = get_test_env();
    let systray_mod = find_builtin(&env, "systray", "rhai");
    let mut metrics_mod = find_builtin(&env, "metrics", "rhai");
    let hub = SignalHub::new(Config::default());
    hub.metrics_tx().send(sample_metrics_state()).unwrap();
    metrics_mod.refresh(&hub, &[SignalKind::Metrics]);

    let _ = render_on(systray_mod.as_ref(), "DP-1");
    let metrics_node = render_on(metrics_mod.as_ref(), "DP-1");
    assert_eq!(metrics_node.tag(), NodeTag::Flex);
}

/// Renders the built-in metrics widget of `engine` with temperature on in Celsius and
/// `temperature` as the sampled value, and returns every text it shows.
fn render_metrics_texts(
    engine: &str,
    temperature: Option<cranky_events::state::metrics::Temperature>,
) -> Vec<String> {
    use cranky_config::domain::MetricsConfig;
    use cranky_events::state::metrics::MetricsState;
    let env = get_test_env();
    let mut metrics_mod = init_builtin(&env, ("metrics", engine), ModuleOptions::default());
    let hub = SignalHub::new(Config::default());
    let config: MetricsConfig =
        serde_json::from_value(serde_json::json!({ "temperature": "celsius" })).unwrap();
    let metrics_state = MetricsState::default()
        .with_temperature(temperature)
        .with_config(config);
    hub.metrics_tx().send(metrics_state).unwrap();
    metrics_mod.refresh(&hub, &[SignalKind::Metrics]);

    let mut texts = Vec::new();
    collect_texts(&render_on(metrics_mod.as_ref(), "DP-1"), &mut texts);
    texts
}

#[test]
fn test_metrics_widget_shows_the_temperature_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let texts = render_metrics_texts(
            engine,
            Some(cranky_events::state::metrics::Temperature::new(45.0)),
        );
        assert!(texts.contains(&"TMP".to_string()), "{engine}: {texts:?}");
        assert!(texts.contains(&"45.0°C".to_string()), "{engine}: {texts:?}");
    }
}

#[test]
fn test_metrics_widget_shows_dashes_without_a_temperature_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let texts = render_metrics_texts(engine, None);
        assert!(texts.contains(&"TMP".to_string()), "{engine}: {texts:?}");
        assert!(texts.contains(&"--°C".to_string()), "{engine}: {texts:?}");
    }
}
