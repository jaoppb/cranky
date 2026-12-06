//! Tests of the built-in metrics widget, each one run against both the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use crate::features::metrics::domain::{
    DiskMetric, DiskName, DiskSpace, MemoryBytes, MetricsConfig, MetricsState, MountPoint,
    NetworkSpeed,
};
use crate::shared::config::domain::Config;
use crate::shared::events::signals::{SignalHub, SignalKind};
use crate::shared::primitives::ModuleOptions;

/// The `[metrics]` table read from `json`.
fn config(json: serde_json::Value) -> MetricsConfig {
    serde_json::from_value(json).unwrap()
}

/// Every text the built-in metrics widget of `engine` renders for `state`.
fn texts_for(engine: &str, state: MetricsState) -> Vec<String> {
    let env = get_test_env();
    let mut module = init_builtin(&env, ("metrics", engine), ModuleOptions::default());
    let hub = SignalHub::new(Config::default());
    hub.metrics_tx().send(state).unwrap();
    module.refresh(&hub, &[SignalKind::Metrics]);
    let mut texts = Vec::new();
    collect_texts(&render_on(module.as_ref(), "DP-1"), &mut texts);
    texts
}

#[test]
fn test_network_shows_rates_per_second_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let state = MetricsState {
            network_rx: NetworkSpeed::new(1536),
            network_tx: NetworkSpeed::new(200),
            config: config(serde_json::json!({ "cpu": "disabled", "network": "tx_rx" })),
            ..MetricsState::default()
        };
        let texts = texts_for(engine, state);
        let expected = "▼1.5 KB/s ▲200.0 B/s".to_string();
        assert!(texts.contains(&expected), "{engine}: {texts:?}");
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

/// The DSK text of `engine` for `/boot` listed before `/` and `/home`, with `[metrics]` set
/// from `json`, or `None` when it shows no DSK item.
fn disk_text(engine: &str, json: serde_json::Value) -> Option<String> {
    let state = MetricsState {
        disks: vec![
            disk("sda1", "/boot", 100),
            disk("sda2", "/", 250),
            disk("sdb1", "/home", 900),
        ],
        config: config(json),
        ..MetricsState::default()
    };
    let texts = texts_for(engine, state);
    let position = texts.iter().position(|text| text == "DSK")?;
    texts.get(position.saturating_add(1)).cloned()
}

#[test]
fn test_disk_shows_the_configured_mount_not_the_first_disk_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let root = disk_text(
            engine,
            serde_json::json!({ "cpu": "disabled", "disk": "absolute" }),
        );
        assert_eq!(root.as_deref(), Some("250.0 B"), "{engine}");
        let home =
            serde_json::json!({ "cpu": "disabled", "disk": "absolute", "disk_mount": "/home" });
        assert_eq!(
            disk_text(engine, home).as_deref(),
            Some("900.0 B"),
            "{engine}"
        );
    }
}

#[test]
fn test_disk_is_hidden_when_the_configured_mount_is_absent_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let json = serde_json::json!({ "disk": "percentual", "disk_mount": "/data" });
        assert_eq!(disk_text(engine, json), None, "{engine}");
    }
}
