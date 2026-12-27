//! Copies the signals the hub reports as changed into a Lua state's `signals` global.
use super::convert::LuaMonitor;
use super::convert::to_lua;
use crate::adapters::shared::signals::{SignalSink, publish_changed};
use cranky_events::signals::{SignalHub, SignalKind};
use mlua::{Function, Lua};
use std::time::Instant;

pub(crate) struct LuaStateSynchronizer;

impl LuaStateSynchronizer {
    /// Publishes the monitors of `hub` to the script, without running its `refresh`.
    ///
    /// # Errors
    ///
    /// Returns `mlua::Error` if setting globals fails.
    pub(crate) fn sync_monitors(lua: &Lua, hub: &SignalHub) -> mlua::Result<()> {
        publish_monitors(lua, &lua.globals(), hub)
    }

    /// # Errors
    ///
    /// Returns `mlua::Error` if setting globals fails.
    pub(crate) fn sync(lua: &Lua, hub: &SignalHub, changed: &[SignalKind]) -> mlua::Result<()> {
        let globals = lua.globals();
        let mut signals = SignalsTable {
            lua,
            table: signals_table(lua, &globals)?,
        };
        publish_changed(&mut signals, hub, changed)?;
        publish_monitors(lua, &globals, hub)?;
        call_refresh(&globals)
    }
}

/// The `signals` global of the state, created and set when the script has none.
fn signals_table(lua: &Lua, globals: &mlua::Table) -> mlua::Result<mlua::Table> {
    if let Some(table) = globals.get::<Option<mlua::Table>>("signals")? {
        return Ok(table);
    }
    let table = lua.create_table()?;
    globals.set("signals", table.clone())?;
    Ok(table)
}

/// A state's `signals` table, with the state its values are created in.
struct SignalsTable<'lua> {
    lua: &'lua Lua,
    table: mlua::Table,
}

impl SignalSink for SignalsTable<'_> {
    type Error = mlua::Error;

    /// Sets `key` to `value` converted to Lua, unless it does not convert.
    fn set(&mut self, key: &str, value: &impl serde::Serialize) -> mlua::Result<()> {
        match to_lua(self.lua, value) {
            Ok(converted) => self.table.set(key, converted),
            Err(error) => {
                log_conversion_failed(key, &error);
                Ok(())
            }
        }
    }
}

/// Publishes the monitors of `hub` as `_raw_monitors`, and the focused one, if any, as
/// `_raw_focused_monitor`.
fn publish_monitors(lua: &Lua, globals: &mlua::Table, hub: &SignalHub) -> mlua::Result<()> {
    let monitor_infos = hub.get_monitor_infos();
    let mon_table = lua.create_table()?;
    let mut focused_mon = None;
    for (index, info) in monitor_infos.into_iter().enumerate() {
        if info.is_focused() {
            focused_mon = Some(LuaMonitor(info.clone()));
        }
        mon_table.set(index.saturating_add(1), LuaMonitor(info))?;
    }
    globals.set("_raw_monitors", mon_table)?;
    globals.set("_raw_focused_monitor", focused_mon)
}

/// Runs the script's `refresh` when it defines one, logging how long it took; a failure is the
/// error, which the module logs.
fn call_refresh(globals: &mlua::Table) -> mlua::Result<()> {
    let Ok(refresh_fn) = globals.get::<Function>("refresh") else {
        return Ok(());
    };
    let start = Instant::now();
    refresh_fn.call::<()>(())?;
    log_refresh_called(start);
    Ok(())
}

/// Logs the `signals.<key>` value that failed to convert to a Lua value with `error`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_conversion_failed(key: &str, error: &mlua::Error) {
    tracing::error!(signal = key, "Failed to convert a signal to Lua: {error}");
}

/// Logs a script `refresh` that ran, with how long it took since `start`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_refresh_called(start: Instant) {
    tracing::debug!(
        duration_ms = start.elapsed().as_millis(),
        duration_micros = start.elapsed().as_micros(),
        "Lua refresh function called successfully"
    );
}
