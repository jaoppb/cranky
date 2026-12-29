//! The `AnyModulePort` implementation of a Lua module.
//!
//! It also holds the steps of its render: calling the script with its monitor, and the error when
//! that fails.
use super::bar::set_bar;
use super::bound_value::to_lua_value;
use super::convert::LuaMonitor;
use super::metadata::{evaluate_metadata, setup_config_tables};
use super::module::LuaModule;
use super::sync::LuaStateSynchronizer;
use super::vnode_parser::value_to_vnode;
use crate::adapters::shared::render::monitor_for_render as shared_monitor_for_render;
use cranky_config::domain::ModuleConfig;
use cranky_dbus::domain::DBusSubscription;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::{
    AnyModulePort, BarView, DeprecatedName, InitContext, LibraryRecord, ModuleInitError,
    RenderContext, ScriptArgs, ScriptError,
};
use cranky_primitives::{MonitorId, ScriptMonitorInfo};
use cranky_render::vdom::domain::VNode;
use mlua::Lua;
use std::sync::MutexGuard;
use std::time::Instant;

impl LuaModule {
    /// The module's Lua state, locked; a lock poisoned by a panic in another call is taken over.
    fn locked_state(&self) -> MutexGuard<'_, Lua> {
        self.lua
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Runs the module's source in `lua`, then its `init` when the script defines one.
    fn run_source_and_init(&self, lua: &Lua) -> Result<(), ModuleInitError> {
        lua.load(&self.source)
            .set_name(&self.name)
            .exec()
            .map_err(|error| {
                ModuleInitError::ScriptError(format!("Lua load error in {}: {error}", self.name))
            })?;
        let Ok(init_fn) = lua.globals().get::<mlua::Function>("init") else {
            return Ok(());
        };
        init_fn.call::<()>(()).map_err(|error| {
            ModuleInitError::ScriptError(format!("Lua init error in {}: {error}", self.name))
        })
    }
}

impl AnyModulePort for LuaModule {
    fn init(
        &mut self,
        config: &ModuleConfig,
        ctx: &InitContext<'_>,
    ) -> Result<(), ModuleInitError> {
        self.bar = ctx.bar().clone();
        self.wording.set(ctx.config().wording());
        let (subs, dbus_subs, styles) = {
            let lua = self.locked_state();
            publish_bar(&lua, &self.name, ctx.bar());
            setup_config_tables(&lua, config, ctx.config())?;
            self.run_source_and_init(&lua)?;
            let meta = evaluate_metadata(&lua, (&self.name, &self.libraries));
            drop(lua);
            meta
        };

        self.cached_subs = subs;
        self.cached_dbus_subs = dbus_subs;
        self.cached_styles = styles;

        Ok(())
    }

    fn subscriptions(&self) -> &[SignalKind] {
        &self.cached_subs
    }

    fn dbus_subscriptions(&self) -> &[DBusSubscription] {
        &self.cached_dbus_subs
    }

    fn styles(&self) -> &[cranky_render::styling::domain::StyleSheetName] {
        &self.cached_styles
    }

    fn library_record(&self) -> LibraryRecord {
        self.libraries.asked()
    }

    fn deprecated_names(&self) -> Vec<DeprecatedName> {
        self.libraries.deprecated()
    }

    fn try_refresh(&mut self, hub: &SignalHub, changed: &[SignalKind]) -> Result<(), ScriptError> {
        let start = Instant::now();
        log_refreshing(changed);
        self.time.record(hub, changed);
        let lua = self.locked_state();
        match LuaStateSynchronizer::sync(&lua, hub, changed) {
            Ok(()) => {
                log_refresh_completed(changed, start);
                Ok(())
            }
            Err(error) => {
                log_refresh_failed(changed, &error);
                Err(ScriptError)
            }
        }
    }

    fn sync_monitors(&mut self, hub: &SignalHub) {
        let synced = LuaStateSynchronizer::sync_monitors(&self.locked_state(), hub);
        if let Err(error) = synced {
            log_monitors_failed(&error);
        }
    }

    fn try_render(&self, ctx: &RenderContext<'_>) -> Result<VNode, ScriptError> {
        let monitor = ctx.monitor();
        let start = Instant::now();
        let render_result = {
            let lua = self.locked_state();
            publish_bar(&lua, &self.name, ctx.bar());
            let res = call_render(&lua, monitor);
            publish_bar(&lua, &self.name, &self.bar);
            drop(lua);
            res
        };

        match render_result {
            Ok(Ok(Ok(node))) => {
                log_render_completed(&self.name, monitor, start);
                return Ok(node);
            }
            Ok(Ok(Err(error))) => log_render_output_rejected(&self.name, monitor, &error),
            Ok(Err(error)) => log_render_failed(&self.name, monitor, &error),
            Err(_) => {}
        }

        Err(ScriptError)
    }

    fn call_function_with_args(
        &mut self,
        name: &cranky_primitives::FunctionName,
        args: &ScriptArgs,
    ) -> Result<(), ModuleInitError> {
        self.popups.close_on_dismissal(name, args);
        let res = {
            let lua = self.locked_state();
            let globals = lua.globals();

            let call_res = globals
                .get::<mlua::Function>(name.as_str())
                .map(|func| call_with_args(&lua, &func, args));
            drop(globals);
            drop(lua);
            call_res
        };

        res.unwrap_or(Ok(())).map_err(|error| {
            ModuleInitError::ScriptError(format!("Failed to call function '{name}': {error}"))
        })
    }

    fn take_bar_commands(&mut self) -> Vec<cranky_render::vdom::domain::BarCommand> {
        self.bar_outbox.take()
    }

    fn take_audio_requests(&mut self) -> Vec<cranky_events::state::audio::AudioRequest> {
        self.audio_outbox.take()
    }

    fn take_notification_requests(
        &mut self,
    ) -> Vec<cranky_events::state::notifications::NotificationRequest> {
        self.notifications.take()
    }

    fn take_brightness_requests(
        &mut self,
    ) -> Vec<cranky_events::state::brightness::BrightnessRequest> {
        self.brightness_outbox.take()
    }

    fn take_process_watch(&mut self) -> Option<cranky_events::signals::ProcessWatch> {
        self.process_watch.take()
    }

    fn take_mpris_controls(&mut self) -> Vec<cranky_events::state::mpris::MprisControl> {
        self.mpris.take_controls()
    }

    fn take_menu_request(&mut self) -> Option<cranky_events::state::systray::MenuRequest> {
        self.menu.take()
    }

    fn take_position_watch(&mut self) -> Option<cranky_events::signals::PositionWatch> {
        self.mpris.take_watch()
    }
}

/// Makes `bar` what the script's `bar` global describes, logging a failure.
fn publish_bar(lua: &Lua, module: &str, bar: &BarView) {
    if let Err(error) = set_bar(lua, bar) {
        log_bar_failed(module, &error);
    }
}

/// Logs that the `bar` global of module `module` could not be set.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_bar_failed(module: &str, error: &mlua::Error) {
    tracing::error!(module = %module, err = ?error, "Failed to set the Lua `bar` global");
}

/// Calls `func` with the event context as a table, then the bound values.
fn call_with_args(lua: &Lua, func: &mlua::Function, args: &ScriptArgs) -> mlua::Result<()> {
    let values = std::iter::once(to_lua_value(lua, &args.ctx().to_value()))
        .chain(args.bound().iter().map(|value| to_lua_value(lua, value)))
        .collect::<mlua::Result<mlua::MultiValue>>()?;
    func.call::<()>(values)
}

/// Logs a refresh of `changed` starting.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_refreshing(changed: &[SignalKind]) {
    tracing::debug!(?changed, "Refreshing LuaModulePort");
}

/// Logs a refresh that published `changed` and ran the script, with how long it took since `start`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_refresh_completed(changed: &[SignalKind], start: Instant) {
    tracing::debug!(
        ?changed,
        duration_ms = start.elapsed().as_millis(),
        duration_micros = start.elapsed().as_micros(),
        "LuaModulePort refresh completed successfully"
    );
}

/// Logs a refresh of `changed` that failed with `error`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_refresh_failed(changed: &[SignalKind], error: &mlua::Error) {
    tracing::error!(?changed, err = ?error, "LuaModulePort refresh failed");
}

/// Logs a render of module `name` on `monitor`, with how long it took since `start`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_render_completed(name: &str, monitor: &MonitorId, start: Instant) {
    tracing::debug!(
        module = %name,
        monitor = %monitor,
        duration_ms = start.elapsed().as_millis(),
        duration_micros = start.elapsed().as_micros(),
        "Lua render completed successfully"
    );
}

/// Logs a render of module `name` on `monitor` whose value is no node.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_render_output_rejected(name: &str, monitor: &MonitorId, error: &mlua::Error) {
    tracing::error!(
        module = %name,
        monitor = %monitor,
        err = ?error,
        "Failed to convert Lua return value to VNode"
    );
}

/// Logs a render of module `name` on `monitor` whose `render` call failed.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_render_failed(name: &str, monitor: &MonitorId, error: &mlua::Error) {
    tracing::error!(
        module = %name,
        monitor = %monitor,
        err = ?error,
        "Lua render_fn execution failed"
    );
}

/// Calls the script's `render` with the monitor whose id is `monitor` and converts what it
/// returns: the outer error is a missing `render`, the middle one a failed call and the inner one
/// a value that is no node.
fn call_render(lua: &Lua, monitor: &MonitorId) -> mlua::Result<mlua::Result<mlua::Result<VNode>>> {
    let globals = lua.globals();
    let lua_monitor = monitor_for_render(&globals, monitor);
    globals.get::<mlua::Function>("render").map(|render_fn| {
        render_fn
            .call::<mlua::Value>(lua_monitor)
            .map(|val| value_to_vnode(lua, val))
    })
}

/// Logs that the monitors could not be published to the script, with `error`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_monitors_failed(error: &mlua::Error) {
    tracing::error!("Failed to publish the monitors to Lua: {error}");
}

/// The monitor the last refresh listed with the id `monitor`, or one built from the id when it
/// listed none.
fn monitor_for_render(globals: &mlua::Table, monitor: &MonitorId) -> LuaMonitor {
    let listed = globals
        .get::<Option<mlua::Table>>("_raw_monitors")
        .ok()
        .flatten()
        .map_or_else(Vec::new, |raw_monitors| listed_monitors(&raw_monitors));
    LuaMonitor(shared_monitor_for_render(listed, monitor))
}

/// The monitors of `raw_monitors`, skipping entries that are no monitor.
fn listed_monitors(raw_monitors: &mlua::Table) -> Vec<ScriptMonitorInfo> {
    raw_monitors
        .sequence_values::<mlua::Value>()
        .filter_map(|pair| {
            let Ok(mlua::Value::UserData(user_data)) = pair else {
                return None;
            };
            let monitor = user_data.borrow::<LuaMonitor>().ok()?;
            Some(monitor.0.clone())
        })
        .collect()
}
