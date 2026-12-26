//! Tests of the built-in metrics module, each one run against both the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::{collect_texts, find_builtin, get_test_env, init_builtin, render_on};
use super::vertical_bar_helper_tests::{init_in_bar, render_in_bar, vertical_bar};
use cranky_config::domain::Config;
use cranky_config::domain::MetricsConfig;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::metrics::{
    DiskMetric, DiskName, DiskSpace, MemoryBytes, MetricsState, MountPoint, NetworkSpeed,
};
use cranky_module_runtime::ports::BarView;
use cranky_primitives::{BarName, Edge, ModuleOptions};
use cranky_render::styling::domain::ClassNameList;
use cranky_render::vdom::domain::{NodeTag, VNode};

/// The `[metrics]` table read from `json`.
fn config(json: serde_json::Value) -> MetricsConfig {
    serde_json::from_value(json).unwrap()
}

/// The root the built-in metrics module of `engine` renders for `state`, under a top bar.
fn root_for(engine: &str, state: MetricsState) -> VNode {
    let env = get_test_env();
    let mut module = init_builtin(&env, ("metrics", engine), ModuleOptions::default());
    let hub = SignalHub::new(Config::default());
    hub.metrics_tx().send(state).unwrap();
    module.refresh(&hub, &[SignalKind::Metrics]);
    render_on(module.as_ref(), "DP-1")
}

/// The label and value of every item the module renders for `state`, in order.
fn items_for(engine: &str, state: MetricsState) -> Vec<(String, String)> {
    root_for(engine, state)
        .children()
        .iter()
        .map(item)
        .collect()
}

/// The label and value of one item: a label text followed by a value text.
fn item(node: &VNode) -> (String, String) {
    let mut texts = Vec::new();
    collect_texts(node, &mut texts);
    let [label, value] = texts.as_slice() else {
        panic!("an item with a label and a value: {node:?}")
    };
    (label.clone(), value.clone())
}

/// What the item labelled `label` shows, if the module renders one.
fn shown<'items>(items: &'items [(String, String)], label: &str) -> Option<&'items str> {
    items
        .iter()
        .find(|(item_label, _)| item_label == label)
        .map(|(_, value)| value.as_str())
}

/// The class names of every item of `state`, in order.
fn item_classes(engine: &str, state: MetricsState) -> Vec<ClassNameList> {
    root_for(engine, state)
        .children()
        .iter()
        .map(|node| node.class_names().cloned().unwrap_or_default())
        .collect()
}

/// The class names `names`, separated by spaces.
fn classes(names: &str) -> ClassNameList {
    ClassNameList::parse(names).unwrap()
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
        let expected = "\u{f072e} 1.5 KB/s \u{f0737} 200.0 B/s";
        assert_eq!(shown(&items, "NET"), Some(expected), "{engine}");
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
fn disk_items(engine: &str, json: serde_json::Value) -> Vec<(String, String)> {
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
        assert_eq!(shown(&root, "DSK"), Some("250.0 B"), "{engine}");
        let home = serde_json::json!({ "disk": "percentual", "disk_mount": "/home" });
        let home = disk_items(engine, home);
        assert_eq!(shown(&home, "DSK"), Some("90"), "{engine}");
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
) -> Vec<(String, String)> {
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
        assert_eq!(shown(&percent, "SWP"), Some("25"), "{engine}");
        let absolute = swap_items(
            engine,
            (512, 1024),
            serde_json::json!({ "swap": "absolute" }),
        );
        assert_eq!(shown(&absolute, "SWP"), Some("512.0 B"), "{engine}");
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

/// The CPU item of `engine` at `usage` over four cores, with the CPU mode set to `mode`: its
/// text and its class.
fn cpu_shown(engine: &str, usage: f32, mode: &str) -> Option<(String, ClassNameList)> {
    use cranky_events::state::metrics::CpuUsage;
    let state = MetricsState::default()
        .with_cpu_usage(CpuUsage::new(usage))
        .with_per_core(vec![CpuUsage::new(0.0); 4])
        .with_config(config(serde_json::json!({ "cpu": mode })));
    let items = items_for(engine, state.clone());
    let position = items.iter().position(|(label, _)| label == "CPU")?;
    let class = item_classes(engine, state).swap_remove(position);
    Some((items.get(position)?.1.clone(), class))
}

#[test]
fn test_cpu_writes_the_sum_over_the_cores_and_levels_its_share_in_percentage_nproc_lua_and_rhai() {
    let shown = |text: &str, class: &str| Some((text.to_string(), classes(class)));
    for engine in ["lua", "rhai"] {
        for (usage, mode, expected) in [
            (196.0, "percentage_nproc", shown("196", "item")),
            (250.0, "percentage_nproc", shown("250", "item warning")),
            (320.0, "percentage_nproc", shown("320", "item critical")),
            (49.0, "percentage_0_100", shown("49", "item")),
            (50.0, "percentage_0_100", shown("50", "item warning")),
            (80.0, "percentage_0_100", shown("80", "item critical")),
            (50.0, "disabled", None),
        ] {
            assert_eq!(
                cpu_shown(engine, usage, mode),
                expected,
                "{engine} {usage} {mode}"
            );
        }
    }
}

/// The text and class of the temperature item at `degrees` on the scale `scale`.
fn temperature_shown(engine: &str, degrees: f32, scale: &str) -> (String, ClassNameList) {
    use cranky_events::state::metrics::Temperature;
    let state = MetricsState::default()
        .with_temperature(Some(Temperature::new(degrees)))
        .with_config(config(
            serde_json::json!({ "cpu": "disabled", "memory": "disabled", "temperature": scale }),
        ));
    let value = items_for(engine, state.clone()).swap_remove(0).1;
    (value, item_classes(engine, state).swap_remove(0))
}

#[test]
fn test_the_temperature_takes_the_dashboard_levels_on_both_scales_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        for (degrees, scale, text, class) in [
            (69.0, "celsius", "69.0°C", "item"),
            (70.0, "celsius", "70.0°C", "item warning"),
            (85.0, "celsius", "85.0°C", "item critical"),
            (157.0, "fahrenheit", "157.0°F", "item"),
            (158.0, "fahrenheit", "158.0°F", "item warning"),
            (185.0, "fahrenheit", "185.0°F", "item critical"),
        ] {
            let expected = (text.to_string(), classes(class));
            assert_eq!(
                temperature_shown(engine, degrees, scale),
                expected,
                "{engine}"
            );
        }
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
        assert_eq!(shown(&items, "RAM"), Some("1.6 KB"), "{engine}");
        assert_eq!(shown(&items, "TMP"), Some("45.1°C"), "{engine}");
    }
}

/// Readings at each limit of a vertical bar's four characters: the top unit, the first amount
/// that needs the next one, both network directions and a temperature.
fn readings_too_wide_for_a_vertical_bar() -> cranky_events::state::metrics::MetricsState {
    use cranky_events::state::metrics::Temperature;
    let widest = 1_023 * (1 << 30) + 900 * (1 << 20);
    MetricsState::default()
        .with_memory_used(MemoryBytes::new(widest))
        .with_swap_used(MemoryBytes::new(1_000 << 20))
        .with_swap_total(MemoryBytes::new(2 << 30))
        .with_network_rx(NetworkSpeed::new(1_072_600_000))
        .with_network_tx(NetworkSpeed::new(200))
        .with_temperature(Some(Temperature::new(45.06)))
        .with_config(config(serde_json::json!({
            "cpu": "disabled", "memory": "absolute", "swap": "absolute", "network": "tx_rx",
            "temperature": "celsius",
        })))
}

/// A vertical bar holds four characters: a rounded number and a unit letter, the next unit when
/// that is too long, each network arrow on its own line and the temperature without its unit.
#[test]
fn test_a_vertical_bar_writes_compact_readings_lua_and_rhai() {
    let state = readings_too_wide_for_a_vertical_bar();
    let bar = vertical_bar(Edge::Left);
    for engine in ["lua", "rhai"] {
        let mut module = init_in_bar(("metrics", engine), ModuleOptions::default(), &bar);
        let hub = SignalHub::new(Config::default());
        hub.metrics_tx().send(state.clone()).unwrap();
        module.refresh(&hub, &[SignalKind::Metrics]);
        let mut texts = Vec::new();
        collect_texts(&render_in_bar(module.as_ref(), &bar), &mut texts);
        let expected = [
            "RAM",
            "1.0T",
            "SWP",
            "1.0G",
            "NET",
            "\u{f072e}",
            "1.0G",
            "\u{f0737}",
            "200B",
            "TMP",
            "45°",
        ];
        assert_eq!(texts, expected, "{engine}");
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

/// Renders the built-in metrics module of `engine` with temperature on in Celsius and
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
fn test_metrics_module_shows_the_temperature_lua_and_rhai() {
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
fn test_metrics_module_shows_dashes_without_a_temperature_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let texts = render_metrics_texts(engine, None);
        assert!(texts.contains(&"TMP".to_string()), "{engine}: {texts:?}");
        assert!(texts.contains(&"--°C".to_string()), "{engine}: {texts:?}");
    }
}

/// What the metrics module of `engine` renders as a module of `bar` for the sample metrics.
fn render_sample_in(engine: &str, bar: &BarView) -> VNode {
    let mut module = init_in_bar(("metrics", engine), ModuleOptions::default(), bar);
    let hub = SignalHub::new(Config::default());
    hub.metrics_tx().send(sample_metrics_state()).unwrap();
    module.refresh(&hub, &[SignalKind::Metrics]);
    render_in_bar(module.as_ref(), bar)
}

/// The tag and classes of `tree` and of everything under it, ignoring node ids.
fn shape(tree: &VNode) -> String {
    let kids: Vec<_> = tree.children().iter().map(shape).collect();
    format!("{:?}.{:?}.{kids:?}", tree.tag(), tree.class_names())
}

/// A vertical bar draws the same items as a horizontal one; only the sheet turns them.
#[test]
fn test_the_items_are_the_same_in_every_bar_and_hold_no_progress_bar_lua_and_rhai() {
    let top = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    for engine in ["lua", "rhai"] {
        let horizontal = shape(&render_sample_in(engine, &top));
        assert!(!horizontal.contains("Progress"), "{engine}: {horizontal}");
        for edge in [Edge::Left, Edge::Right] {
            let vertical = render_sample_in(engine, &vertical_bar(edge));
            assert_eq!(shape(&vertical), horizontal, "{engine} {edge:?}");
        }
    }
}

/// Lua and Rhai render the same tree in a vertical bar.
#[test]
fn test_the_lua_and_the_rhai_metrics_render_the_same_tree_in_a_vertical_bar() {
    for edge in [Edge::Left, Edge::Right] {
        let bar = vertical_bar(edge);
        let lua = render_sample_in("lua", &bar);
        let rhai = render_sample_in("rhai", &bar);
        assert_eq!(shape(&lua), shape(&rhai), "{edge:?}");
        let (mut lua_texts, mut rhai_texts) = (Vec::new(), Vec::new());
        collect_texts(&lua, &mut lua_texts);
        collect_texts(&rhai, &mut rhai_texts);
        assert_eq!(lua_texts, rhai_texts, "{edge:?}");
    }
}

/// The stylesheet stacks the metrics, and each label over its number, in a vertical bar only.
#[test]
fn test_the_metrics_stylesheet_stacks_items_in_a_column_only_in_a_vertical_bar() {
    let css = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/styles/metrics.css"
    ));
    for selector in [".container:vertical", ".item:vertical"] {
        let (_, rest) = css.split_once(selector).unwrap();
        let rule = rest.split('}').next().unwrap();
        assert!(
            rule.contains("flex-direction: column"),
            "{selector}: {rule}"
        );
    }
    let plain = css.split(".container:vertical").next().unwrap();
    assert!(!plain.contains("flex-direction"), "{plain}");
}
