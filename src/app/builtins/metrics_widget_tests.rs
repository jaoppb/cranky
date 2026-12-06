//! Tests of the built-in metrics widget, each one run against both the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use crate::features::metrics::domain::{MetricsConfig, MetricsState, NetworkSpeed};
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
