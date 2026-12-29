//! The `AnyModulePort` implementation of a Rhai module.
//!
//! It also holds the steps of its render: the monitor it gets, and the node its output becomes, or
//! the error when that fails.
use super::api::RhaiScript;
use super::bar::set_bar;
use super::bound_value::to_rhai_value;
use super::helpers::{is_missing, monitor_info_to_rhai_map};
use super::metadata::{evaluate_metadata, setup_config_maps};
use super::module::RhaiModule;
use super::slider_map::lower_sliders;
use super::sync::RhaiStateSynchronizer;
use crate::adapters::shared::render::monitor_for_render as shared_monitor_for_render;
use cranky_config::domain::ModuleConfig;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::{
    AnyModulePort, DeprecatedName, InitContext, LibraryRecord, ModuleInitError, RenderContext,
    ScriptArgs, ScriptError,
};
use cranky_primitives::{MonitorId, ScriptMonitorInfo};
use cranky_render::vdom::domain::VNode;
use rhai::{Dynamic, Engine, EvalAltResult, Scope};
use std::sync::MutexGuard;

impl AnyModulePort for RhaiModule {
    fn init(
        &mut self,
        config: &ModuleConfig,
        ctx: &InitContext<'_>,
    ) -> Result<(), ModuleInitError> {
        self.bar = ctx.bar().clone();
        self.wording.set(ctx.config().wording());
        let (subs, dbus_subs, styles) = {
            let (mut scope, engine) = self.locked_state();
            set_bar(&mut scope, ctx.bar());
            let mut script = RhaiScript::new(&engine, &mut scope, &self.ast);
            setup_config_maps(&mut script, config, ctx.config())?;

            call_init(&mut script, &self.name)?;

            let meta = evaluate_metadata(&mut script, (&self.name, &self.libraries));
            drop(scope);
            drop(engine);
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

    fn dbus_subscriptions(&self) -> &[cranky_dbus::domain::DBusSubscription] {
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
        self.time.record(hub, changed);
        let (mut scope, engine) = self.locked_state();
        let (monitors, refreshed) = RhaiStateSynchronizer::sync(
            &mut RhaiScript::new(&engine, &mut scope, &self.ast),
            hub,
            changed,
        );
        drop(scope);
        drop(engine);
        self.cached_monitors = monitors;
        refreshed
    }

    fn sync_monitors(&mut self, hub: &SignalHub) {
        let (mut scope, engine) = self.locked_state();
        let monitors = RhaiStateSynchronizer::sync_monitors(
            &mut RhaiScript::new(&engine, &mut scope, &self.ast),
            hub,
        );
        drop(scope);
        drop(engine);
        self.cached_monitors = monitors;
    }

    fn try_render(&self, ctx: &RenderContext<'_>) -> Result<VNode, ScriptError> {
        let monitor_map = monitor_info_to_rhai_map(&self.monitor_for_render(ctx.monitor()));

        let call_res = {
            let (mut scope, engine) = self.locked_state();
            set_bar(&mut scope, ctx.bar());
            let res = engine.call_fn::<Dynamic>(&mut scope, &self.ast, "render", (monitor_map,));
            set_bar(&mut scope, &self.bar);
            drop(scope);
            drop(engine);
            res
        };

        node_from_render_output(call_res)
    }

    fn call_function_with_args(
        &mut self,
        name: &cranky_primitives::FunctionName,
        args: &ScriptArgs,
    ) -> Result<(), ModuleInitError> {
        self.popups.close_on_dismissal(name, args);
        let res = {
            let (mut scope, engine) = self.locked_state();
            let mut script = RhaiScript::new(&engine, &mut scope, &self.ast);
            let call_res = call_with_args(&mut script, name.as_str(), args);
            drop(scope);
            drop(engine);
            call_res
        };

        res.or_else(|error| ignore_missing_function(&error, name, &self.ast))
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

impl RhaiModule {
    /// The module's scope and engine, locked in that order; a lock poisoned by a panic in another
    /// call is taken over.
    fn locked_state(&self) -> (MutexGuard<'_, Scope<'static>>, MutexGuard<'_, Engine>) {
        let scope = self
            .scope
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let engine = self
            .engine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (scope, engine)
    }
}

/// Calls the script function `name` with the event context as a map, then the bound values.
fn call_with_args(
    script: &mut RhaiScript<'_>,
    name: &str,
    args: &ScriptArgs,
) -> Result<(), Box<EvalAltResult>> {
    let (engine, scope, ast) = script.parts();
    let values: Vec<Dynamic> = std::iter::once(to_rhai_value(&args.ctx().to_value()))
        .chain(args.bound().iter().map(to_rhai_value))
        .collect();
    engine
        .call_fn::<Dynamic>(scope, ast, name, values)
        .map(|_| ())
}

/// `Ok` when `error` only says the script defines no function `name`, as such a call does nothing;
/// otherwise the error, logged, which includes a function defined for another number of
/// parameters than the context and the bound values it was called with.
fn ignore_missing_function(
    error: &EvalAltResult,
    name: &cranky_primitives::FunctionName,
    ast: &rhai::AST,
) -> Result<(), ModuleInitError> {
    let not_found = matches!(
        error,
        EvalAltResult::ErrorFunctionNotFound(function_name, ..) if function_name == name.as_str()
    );
    let defined = ast
        .iter_functions()
        .any(|function| function.name == name.as_str());
    if not_found && !defined {
        return Ok(());
    }
    let message = if not_found {
        format!(
            "{error}: a callback takes the event context first, then its bound values, so `fn {name}(ctx, ...)` must declare a parameter for each"
        )
    } else {
        error.to_string()
    };
    log_function_call_failed(name, &message);
    Err(ModuleInitError::ScriptError(message))
}

/// Logs a call of the script function `name` that failed with `message`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_function_call_failed(name: &cranky_primitives::FunctionName, message: &str) {
    tracing::error!("Function call '{}' failed: {message}", name.as_str());
}

/// Runs the script's `init` when it defines one; a failure fails the load, as in Lua.
fn call_init(script: &mut RhaiScript<'_>, module: &str) -> Result<(), ModuleInitError> {
    let (engine, scope, ast) = script.parts();
    match engine.call_fn::<()>(scope, ast, "init", ()) {
        Err(error) if !is_missing(&error, ast, "init") => Err(ModuleInitError::ScriptError(
            format!("Rhai init error in {module}: {error}"),
        )),
        _ => Ok(()),
    }
}

/// Logs a render whose value does not deserialize into a node.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_render_output_rejected(error: &EvalAltResult) {
    tracing::error!("Failed to deserialize render output in rhai module: {error}");
}

/// Logs a failed `render` call.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_render_failed(error: &EvalAltResult) {
    tracing::error!("Module render error in rhai: {error:?}");
}

impl RhaiModule {
    /// The monitor the last refresh listed with the id `monitor`, or one built from the id when it
    /// listed none.
    fn monitor_for_render(&self, monitor: &MonitorId) -> ScriptMonitorInfo {
        shared_monitor_for_render(self.cached_monitors.iter().cloned(), monitor)
    }
}

/// The node the script's `render` returned, or an error, logged, when the call failed or returned
/// something that is no node.
fn node_from_render_output(
    output: Result<Dynamic, Box<EvalAltResult>>,
) -> Result<VNode, ScriptError> {
    match output {
        Ok(mut result) => {
            lower_sliders(&mut result);
            rhai::serde::from_dynamic::<VNode>(&result).map_err(|error| {
                log_render_output_rejected(&error);
                ScriptError
            })
        }
        Err(error) => {
            log_render_failed(&error);
            Err(ScriptError)
        }
    }
}
