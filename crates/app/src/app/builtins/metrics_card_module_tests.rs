//! Tests of the built-in `metrics_card` module, each one run against both the Lua and the Rhai
//! script so the two stay mirrored.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::{Config, MetricsConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::metrics::{
    CpuUsage, DiskMetric, DiskName, DiskSpace, MemoryBytes, MetricsState, MountPoint, Temperature,
};
use cranky_primitives::{DynamicValue, ModuleOptions};
use cranky_render::vdom::domain::{VNode, VNodeKind};
use std::collections::HashMap;

const ENGINES: [&str; 2] = ["lua", "rhai"];
const ALL: [&str; 5] = ["CPU", "RAM", "SWP", "DSK", "TMP"];

/// What one row shows.
#[derive(Debug, PartialEq)]
struct Row {
    label: String,
    class: String,
    fill: f32,
    value: String,
    tooltip: Vec<String>,
}

fn config(json: serde_json::Value) -> MetricsConfig {
    serde_json::from_value(json).unwrap()
}

/// Every metric on, the temperature in `unit`.
fn all_on(unit: &str) -> serde_json::Value {
    serde_json::json!({ "disk": "percentual", "temperature": unit })
}

/// A disk mounted on `mount` with `used` of 1000 bytes used.
fn disk(mount: &str, used: u64) -> DiskMetric {
    let space = DiskSpace::new(
        MemoryBytes::new(1000),
        MemoryBytes::new(1000_u64.saturating_sub(used)),
        MemoryBytes::new(used),
    );
    DiskMetric::new(DiskName::new("sda"), MountPoint::new(mount), space)
}

/// 25 % CPU, 600 B of 1000 B of memory, 100 of 400 B of swap, `/boot` and `/` disks, 50 degrees.
fn full_state(json: serde_json::Value) -> MetricsState {
    MetricsState::default()
        .with_cpu_usage(CpuUsage::new(25.0))
        .with_memory_used(MemoryBytes::new(600))
        .with_memory_total(MemoryBytes::new(1000))
        .with_swap_used(MemoryBytes::new(100))
        .with_swap_total(MemoryBytes::new(400))
        .with_disks(vec![disk("/boot", 900), disk("/", 850)])
        .with_temperature(Some(Temperature::new(50.0)))
        .with_config(config(json))
}

fn options(entries: &[(&str, DynamicValue)]) -> ModuleOptions {
    ModuleOptions::new(HashMap::from_iter(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone())),
    ))
}

/// What the card of `engine` renders for `state` with `options`.
fn render(engine: &str, options: ModuleOptions, state: MetricsState) -> VNode {
    let env = get_test_env();
    let mut module = init_builtin(&env, ("metrics_card", engine), options);
    let hub = SignalHub::new(Config::default());
    hub.metrics_tx().send(state).unwrap();
    module.refresh(&hub, &[SignalKind::Metrics]);
    render_on(module.as_ref(), "DP-1")
}

fn texts(node: &VNode) -> Vec<String> {
    let mut texts = Vec::new();
    collect_texts(node, &mut texts);
    texts
}

fn text_of(node: &VNode) -> String {
    let VNodeKind::Text { text } = node.kind() else {
        panic!("a text: {node:?}")
    };
    text.as_str().to_string()
}

fn row(node: &VNode) -> Row {
    let [label, bar, value] = node.children() else {
        panic!("a label, a bar and a value: {node:?}")
    };
    let VNodeKind::Progress { value: fill, .. } = bar.kind() else {
        panic!("a progress bar: {bar:?}")
    };
    Row {
        label: text_of(label),
        class: format!("{:?}", bar.class_names()),
        fill: fill.value(),
        value: text_of(value),
        tooltip: node.tooltip().map_or_default(texts),
    }
}

fn rows(engine: &str, options: ModuleOptions, state: MetricsState) -> Vec<Row> {
    render(engine, options, state)
        .children()
        .iter()
        .map(row)
        .collect()
}

fn labels(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|row| row.label.as_str()).collect()
}

/// The row labelled `label` of the card of `engine` for `state`.
fn row_of(engine: &str, state: MetricsState, label: &str) -> Row {
    rows(engine, ModuleOptions::default(), state)
        .into_iter()
        .find(|row| row.label == label)
        .unwrap_or_else(|| panic!("no {label} row in {engine}"))
}

fn assert_fill(row: &Row, expected: f32) {
    assert!((row.fill - expected).abs() < 1e-4, "{row:?} != {expected}");
}

#[test]
fn test_a_full_state_shows_the_five_rows_with_fill_value_and_tooltip() {
    for engine in ENGINES {
        let shown = rows(
            engine,
            ModuleOptions::default(),
            full_state(all_on("celsius")),
        );
        assert_eq!(labels(&shown), ALL, "{engine}");
        let values: Vec<&str> = shown.iter().map(|row| row.value.as_str()).collect();
        assert_eq!(values, ["25%", "60%", "25%", "85%", "50°C"], "{engine}");
        for (row, fill) in shown.iter().zip([0.25, 0.6, 0.25, 0.85, 0.5]) {
            assert_fill(row, fill);
        }
        let tooltips: Vec<Vec<String>> = shown.iter().map(|row| row.tooltip.clone()).collect();
        let expected: [&[&str]; 5] = [
            &[],
            &["600.0 B / 1000.0 B"],
            &["100.0 B / 400.0 B"],
            &["/: 850.0 B / 1000.0 B"],
            &[],
        ];
        assert_eq!(tooltips, expected, "{engine}");
    }
}

#[test]
fn test_the_bar_class_follows_the_fill_at_50_and_80_percent() {
    for engine in ENGINES {
        for (usage, class) in [
            (49.0, "progress"),
            (50.0, "warning"),
            (79.0, "warning"),
            (80.0, "critical"),
        ] {
            let state = full_state(all_on("celsius")).with_cpu_usage(CpuUsage::new(usage));
            let cpu = row_of(engine, state, "CPU");
            assert!(cpu.class.contains(class), "{engine} {usage} {cpu:?}");
            assert_eq!(
                cpu.class.contains("warning") || cpu.class.contains("critical"),
                usage >= 50.0,
                "{engine} {usage}"
            );
        }
    }
}

/// States each missing the data of one row, with the label of that row.
fn states_missing_one_row() -> [(&'static str, MetricsState); 6] {
    [
        (
            "SWP",
            full_state(all_on("celsius")).with_swap_total(MemoryBytes::new(0)),
        ),
        (
            "RAM",
            full_state(all_on("celsius")).with_memory_total(MemoryBytes::new(0)),
        ),
        (
            "DSK",
            full_state(all_on("celsius")).with_disks(vec![disk("/boot", 1)]),
        ),
        ("TMP", full_state(all_on("celsius")).with_temperature(None)),
        (
            "TMP",
            full_state(serde_json::json!({ "disk": "percentual" })),
        ),
        (
            "DSK",
            full_state(serde_json::json!({ "temperature": "celsius" })),
        ),
    ]
}

#[test]
fn test_a_row_without_data_is_omitted() {
    for (gone, state) in states_missing_one_row() {
        for engine in ENGINES {
            let shown = rows(engine, ModuleOptions::default(), state.clone());
            let expected: Vec<&str> = ALL.into_iter().filter(|label| *label != gone).collect();
            assert_eq!(labels(&shown), expected, "{engine} without {gone}");
        }
    }
}

#[test]
fn test_a_disabled_mode_omits_its_row() {
    for (key, gone) in [
        ("cpu", "CPU"),
        ("memory", "RAM"),
        ("swap", "SWP"),
        ("disk", "DSK"),
        ("temperature", "TMP"),
    ] {
        let mut json = all_on("celsius");
        json[key] = serde_json::json!("disabled");
        for engine in ENGINES {
            let shown = rows(engine, ModuleOptions::default(), full_state(json.clone()));
            assert!(!labels(&shown).contains(&gone), "{engine} {key}");
            assert_eq!(shown.len(), 4, "{engine} {key}");
        }
    }
}

#[test]
fn test_an_option_set_to_false_omits_its_row() {
    for (key, gone) in [
        ("cpu", "CPU"),
        ("memory", "RAM"),
        ("swap", "SWP"),
        ("disk", "DSK"),
        ("temperature", "TMP"),
    ] {
        for engine in ENGINES {
            let off = options(&[(key, DynamicValue::Bool(false))]);
            let shown = rows(engine, off, full_state(all_on("celsius")));
            let expected: Vec<&str> = ALL.into_iter().filter(|label| *label != gone).collect();
            assert_eq!(labels(&shown), expected, "{engine} {key}");
        }
    }
}

#[test]
fn test_the_temperature_fills_the_bar_against_the_maximum_of_its_unit() {
    for engine in ENGINES {
        for (unit, degrees, fill, value) in [
            ("celsius", 50.0, 0.5, "50°C"),
            ("celsius", 120.0, 1.0, "120°C"),
            ("celsius", -5.0, 0.0, "-5°C"),
            ("fahrenheit", 106.0, 0.5, "106°F"),
        ] {
            let state = full_state(all_on(unit)).with_temperature(Some(Temperature::new(degrees)));
            let row = row_of(engine, state, "TMP");
            assert_fill(&row, fill);
            assert_eq!(row.value, value, "{engine} {unit}");
        }
    }
}

/// What the card of `engine` logs with `options`, and the rows it shows for a full state.
fn logged_rows(engine: &str, options: ModuleOptions) -> (String, Vec<Row>) {
    let mut shown = Vec::new();
    let logs = cranky_test_utils::capture_logs(|| {
        shown = rows(engine, options, full_state(all_on("celsius")));
    });
    (logs, shown)
}

#[test]
fn test_temperature_max_sets_the_full_bar_and_a_bad_one_keeps_the_default() {
    for engine in ENGINES {
        for (value, fill) in [
            (DynamicValue::Number(200.0), 0.25),
            (DynamicValue::Number(62.5), 0.8),
            (DynamicValue::Number(0.0), 0.5),
            (DynamicValue::Number(-10.0), 0.5),
            (DynamicValue::String("80".to_string()), 0.5),
        ] {
            let custom = options(&[("temperature_max", value.clone())]);
            let (logs, shown) = logged_rows(engine, custom);
            assert_fill(shown.last().unwrap(), fill);
            let refused = (fill - 0.5_f32).abs() < f32::EPSILON;
            assert_eq!(
                logs.contains("temperature_max"),
                refused,
                "{engine} {value:?}: {logs}"
            );
        }
    }
}

#[test]
fn test_absolute_mode_writes_the_used_bytes_and_keeps_the_bar() {
    let json = serde_json::json!({ "memory": "absolute", "swap": "absolute", "disk": "absolute" });
    for engine in ENGINES {
        for (label, value, fill) in [
            ("RAM", "600.0 B", 0.6),
            ("SWP", "100.0 B", 0.25),
            ("DSK", "850.0 B", 0.85),
        ] {
            let row = row_of(engine, full_state(json.clone()), label);
            assert_eq!(row.value, value, "{engine} {label}");
            assert_fill(&row, fill);
        }
    }
}

#[test]
fn test_the_configured_mount_is_the_disk_shown() {
    for engine in ENGINES {
        let mut json = all_on("celsius");
        json["disk_mount"] = serde_json::json!("/boot");
        let row = row_of(engine, full_state(json), "DSK");
        assert_fill(&row, 0.9);
        assert_eq!(row.tooltip, ["/boot: 900.0 B / 1000.0 B"], "{engine}");
    }
}

#[test]
fn test_percentage_nproc_writes_the_raw_load_and_fills_against_every_core() {
    for engine in ENGINES {
        let state = full_state(serde_json::json!({ "cpu": "percentage_nproc" }))
            .with_cpu_usage(CpuUsage::new(350.0))
            .with_per_core(vec![CpuUsage::new(0.0); 4]);
        let cpu = row_of(engine, state, "CPU");
        assert_eq!(cpu.value, "350%", "{engine}");
        assert_fill(&cpu, 0.875);
    }
}

#[test]
fn test_the_rows_are_drawn_in_a_card_and_nothing_to_show_is_an_empty_container() {
    for engine in ENGINES {
        let card = render(
            engine,
            ModuleOptions::default(),
            full_state(all_on("celsius")),
        );
        assert!(format!("{:?}", card.class_names()).contains("card"));
        let nothing = options(&ALL_KEYS.map(|key| (key, DynamicValue::Bool(false))));
        let empty = render(engine, nothing, full_state(all_on("celsius")));
        assert!(empty.children().is_empty(), "{engine}");
        let classes = format!("{:?}", empty.class_names());
        assert!(
            classes.contains("container") && !classes.contains("card"),
            "{engine}: {classes}"
        );
    }
}

const ALL_KEYS: [&str; 5] = ["cpu", "memory", "swap", "disk", "temperature"];

/// The tag, classes, texts and tooltips of `tree` and everything under it, ignoring node ids.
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

#[test]
fn test_lua_and_rhai_render_the_same_tree() {
    for unit in ["celsius", "fahrenheit"] {
        let state = full_state(all_on(unit));
        let lua = render("lua", ModuleOptions::default(), state.clone());
        let rhai = render("rhai", ModuleOptions::default(), state);
        assert_eq!(shape(&lua), shape(&rhai), "{unit}");
    }
}
