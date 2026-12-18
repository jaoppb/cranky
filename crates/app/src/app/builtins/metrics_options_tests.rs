//! Tests of the per-module `<metric> = false` option of the built-in metrics widget, run against
//! the Lua and the Rhai script so the two stay mirrored.

use super::tests::{get_test_env, init_builtin, render_on};
use cranky_config::domain::{Config, MetricsConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::metrics::{
    DiskMetric, DiskName, DiskSpace, MemoryBytes, MetricsState, MountPoint,
};
use cranky_primitives::{DynamicValue, ModuleOptions};
use cranky_render::vdom::domain::VNodeKind;
use std::collections::HashMap;

/// Every metric the widget can show, in the order it shows them, as option name and label.
const METRICS: [(&str, &str); 6] = [
    ("cpu", "CPU"),
    ("memory", "RAM"),
    ("swap", "SWP"),
    ("disk", "DSK"),
    ("network", "NET"),
    ("temperature", "TMP"),
];

/// A state with every metric turned on, with swap in use and a disk mounted on `/`.
fn everything_on() -> MetricsState {
    let config: MetricsConfig = serde_json::from_value(serde_json::json!({
        "cpu": "percentage_0_100",
        "memory": "percentual",
        "swap": "percentual",
        "disk": "percentual",
        "network": "tx_rx",
        "temperature": "celsius",
    }))
    .unwrap();
    let space = DiskSpace::new(
        MemoryBytes::new(1000),
        MemoryBytes::new(750),
        MemoryBytes::new(250),
    );
    let disk = DiskMetric::new(DiskName::new("sda"), MountPoint::new("/"), space);
    MetricsState::default()
        .with_swap_used(MemoryBytes::new(256))
        .with_swap_total(MemoryBytes::new(1024))
        .with_disks(vec![disk])
        .with_config(config)
}

/// The option `name` set to `false`.
fn disabled(names: &[&str]) -> ModuleOptions {
    ModuleOptions::new(HashMap::from_iter(
        names
            .iter()
            .map(|name| ((*name).to_string(), DynamicValue::Bool(false))),
    ))
}

/// The labels the metrics widget of `engine` shows for `state` when configured with `options`.
fn labels(engine: &str, options: ModuleOptions, state: MetricsState) -> Vec<String> {
    let env = get_test_env();
    let mut module = init_builtin(&env, ("metrics", engine), options);
    let hub = SignalHub::new(Config::default());
    hub.metrics_tx().send(state).unwrap();
    module.refresh(&hub, &[SignalKind::Metrics]);
    let root = render_on(module.as_ref(), "DP-1");
    root.children()
        .iter()
        .filter_map(|item| {
            match item
                .children()
                .first()
                .map(cranky_render::vdom::domain::VNode::kind)
            {
                Some(VNodeKind::Text { text }) => Some(text.as_str().to_string()),
                _ => None,
            }
        })
        .collect()
}

/// The labels of every metric except the one of `name`.
fn all_but(name: &str) -> Vec<String> {
    METRICS
        .iter()
        .filter(|(option, _)| *option != name)
        .map(|(_, label)| (*label).to_string())
        .collect()
}

#[test]
fn test_the_metrics_widget_shows_every_metric_by_default_lua_and_rhai() {
    let expected: Vec<String> = METRICS
        .iter()
        .map(|(_, label)| (*label).to_string())
        .collect();
    for engine in ["lua", "rhai"] {
        let shown = labels(engine, ModuleOptions::default(), everything_on());
        assert_eq!(shown, expected, "{engine}");
    }
}

#[test]
fn test_a_metric_set_to_false_in_the_module_options_hides_only_that_metric_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        for (option, _) in METRICS {
            let shown = labels(engine, disabled(&[option]), everything_on());
            assert_eq!(shown, all_but(option), "{engine} with {option} = false");
        }
    }
}

#[test]
fn test_several_metrics_set_to_false_are_all_hidden_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let shown = labels(engine, disabled(&["cpu", "network"]), everything_on());
        assert_eq!(shown, ["RAM", "SWP", "DSK", "TMP"], "{engine}");
    }
}

#[test]
fn test_a_metric_the_global_config_disables_stays_hidden_without_the_option_lua_and_rhai() {
    let config: MetricsConfig = serde_json::from_value(serde_json::json!({
        "cpu": "disabled",
        "memory": "percentual",
    }))
    .unwrap();
    for engine in ["lua", "rhai"] {
        let state = MetricsState::default().with_config(config.clone());
        let shown = labels(engine, ModuleOptions::default(), state);
        assert_eq!(shown, ["RAM"], "{engine}");
    }
}
