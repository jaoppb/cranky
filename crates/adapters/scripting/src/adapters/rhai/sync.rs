use super::api::RhaiScript;
use super::helpers::is_missing;
use super::helpers::monitor_info_to_rhai_map;
use crate::adapters::shared::signals::{SignalSink, publish_changed};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::ScriptError;
use cranky_primitives::ScriptMonitorInfo;
use rhai::Dynamic;
use std::convert::Infallible;

pub(super) struct RhaiStateSynchronizer;

impl RhaiStateSynchronizer {
    /// Publishes the `changed` signals and the monitors to the script, runs its `refresh`, and
    /// returns the monitors it was given and whether the `refresh` ran.
    pub(crate) fn sync(
        script: &mut RhaiScript<'_>,
        hub: &SignalHub,
        changed: &[SignalKind],
    ) -> (Vec<ScriptMonitorInfo>, Result<(), ScriptError>) {
        let signals_map = publish_signals(script, hub, changed);
        script.scope_mut().set_value("signals", signals_map.clone());
        let (monitor_infos, sys_map) = read_monitors(script, hub);
        publish_to_cranky(script, signals_map, sys_map);
        let refreshed = call_refresh(script);
        (monitor_infos, refreshed)
    }

    /// Publishes the monitors to the script, without running its `refresh`, and returns them.
    pub(crate) fn sync_monitors(
        script: &mut RhaiScript<'_>,
        hub: &SignalHub,
    ) -> Vec<ScriptMonitorInfo> {
        let (monitor_infos, sys_map) = read_monitors(script, hub);
        let signals_map = script.scope_mut().get_value::<rhai::Map>("signals");
        publish_to_cranky(script, signals_map.unwrap_or_default(), sys_map);
        monitor_infos
    }
}

/// The monitors of `hub`, published to the script, with the `sys` map that lists them.
fn read_monitors(
    script: &mut RhaiScript<'_>,
    hub: &SignalHub,
) -> (Vec<ScriptMonitorInfo>, rhai::Map) {
    let monitor_infos = hub.get_monitor_infos();
    let sys_map = publish_monitors(script, &monitor_infos);
    (monitor_infos, sys_map)
}

/// A script's `signals` map, which the signals are published into.
struct SignalsMap {
    map: rhai::Map,
}

impl SignalSink for SignalsMap {
    type Error = Infallible;

    /// Inserts `value` under `key` as the Rhai value it serialises to (a map, an array or a
    /// scalar); a value that does not convert is logged and left out.
    fn set(&mut self, key: &str, value: &impl serde::Serialize) -> Result<(), Infallible> {
        match rhai::serde::to_dynamic(value) {
            Ok(converted) => {
                self.map.insert(key.into(), converted);
            }
            Err(error) => log_conversion_failed(key, &error),
        }
        Ok(())
    }
}

/// Logs the `signals.<key>` value that failed to convert to a Rhai value with `error`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_conversion_failed(key: &str, error: &rhai::EvalAltResult) {
    tracing::error!(signal = key, "Failed to convert a signal to Rhai: {error}");
}

/// The script's `signals` map with each `changed` signal of `hub` published into it.
fn publish_signals(
    script: &mut RhaiScript<'_>,
    hub: &SignalHub,
    changed: &[SignalKind],
) -> rhai::Map {
    let map = script
        .scope_mut()
        .get_value::<rhai::Map>("signals")
        .unwrap_or_default();
    let mut signals = SignalsMap { map };
    let Ok(()) = publish_changed(&mut signals, hub, changed);
    signals.map
}

/// Publishes `monitor_infos` as `sys.monitors._list`, keeping the rest of `sys`, and returns
/// the `sys` map.
fn publish_monitors(script: &mut RhaiScript<'_>, monitor_infos: &[ScriptMonitorInfo]) -> rhai::Map {
    let monitors_arr: rhai::Array = monitor_infos
        .iter()
        .map(monitor_info_to_rhai_map)
        .map(Dynamic::from)
        .collect();

    let mut sys_map = script
        .scope_mut()
        .get_value::<rhai::Map>("sys")
        .unwrap_or_default();
    let mut monitors_map = sys_map
        .get("monitors")
        .and_then(|value| value.clone().try_cast::<rhai::Map>())
        .unwrap_or_default();
    monitors_map.insert("_list".into(), Dynamic::from(monitors_arr));
    sys_map.insert("monitors".into(), Dynamic::from(monitors_map));
    script.scope_mut().set_value("sys", sys_map.clone());
    sys_map
}

/// Mirrors `signals_map` and `sys_map` into the script's `cranky` map, when it has one.
fn publish_to_cranky(script: &mut RhaiScript<'_>, signals_map: rhai::Map, sys_map: rhai::Map) {
    if let Some(mut cranky_map) = script.scope_mut().get_value::<rhai::Map>("cranky") {
        cranky_map.insert("signals".into(), Dynamic::from(signals_map));
        cranky_map.insert("sys".into(), Dynamic::from(sys_map));
        script.scope_mut().set_value("cranky", cranky_map);
    }
}

/// Runs the script's `refresh` when it defines one, logging why when it fails.
fn call_refresh(script: &mut RhaiScript<'_>) -> Result<(), ScriptError> {
    let (engine, scope, ast) = script.parts();
    let Err(error) = engine.call_fn::<()>(scope, ast, "refresh", ()) else {
        return Ok(());
    };
    if is_missing(&error, ast, "refresh") {
        return Ok(());
    }
    log_refresh_failed(&error);
    Err(ScriptError)
}

/// Logs a script `refresh` that failed with `error`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_refresh_failed(error: &rhai::EvalAltResult) {
    tracing::error!("Rhai refresh error: {error}");
}
