//! The `AnyModulePort` implementation of a Rhai module.
//!
//! It also holds the steps of its render: the monitor it gets, and the node its output becomes, or
//! the empty node when that fails.
use super::api::RhaiScript;
use super::bar::set_bar;
use super::bound_value::to_rhai_value;
use super::helpers::monitor_info_to_rhai_map;
use super::metadata::{evaluate_metadata, setup_config_maps};
use super::module::RhaiModule;
use super::slider_map::lower_sliders;
use super::sync::RhaiStateSynchronizer;
use crate::adapters::shared::render::{
    empty_flex, monitor_for_render as shared_monitor_for_render,
};
use cranky_config::domain::ModuleConfig;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::{
    AnyModulePort, InitContext, ModuleInitError, RenderContext, ScriptArg,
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
        let (subs, dbus_subs, styles) = {
            let (mut scope, engine) = self.locked_state();
            set_bar(&mut scope, ctx.bar());
            let mut script = RhaiScript::new(&engine, &mut scope, &self.ast);
            setup_config_maps(&mut script, config, ctx.config())?;

            // Call init if it exists
            let (script_engine, script_scope, ast) = script.parts();
            let _ = script_engine.call_fn::<()>(script_scope, ast, "init", ());

            let meta = evaluate_metadata(&mut script, &self.name);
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

    fn refresh(&mut self, hub: &SignalHub, changed: &[SignalKind]) {
        let (mut scope, engine) = self.locked_state();
        let monitors = RhaiStateSynchronizer::sync(
            &mut RhaiScript::new(&engine, &mut scope, &self.ast),
            hub,
            changed,
        );
        drop(scope);
        drop(engine);
        self.cached_monitors = monitors;
    }

    fn render(&self, ctx: &RenderContext<'_>) -> VNode {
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
        args: &[ScriptArg],
    ) -> Result<(), ModuleInitError> {
        let res = {
            let (mut scope, engine) = self.locked_state();
            let mut script = RhaiScript::new(&engine, &mut scope, &self.ast);
            let call_res = call_with_args(&mut script, name.as_str(), args);
            drop(scope);
            drop(engine);
            call_res
        };

        res.or_else(|error| ignore_missing_function(&error, name))
    }

    fn take_bar_commands(&mut self) -> Vec<cranky_render::vdom::domain::BarCommand> {
        self.bar_outbox.take()
    }

    fn take_brightness_requests(
        &mut self,
    ) -> Vec<cranky_events::state::brightness::BrightnessRequest> {
        self.brightness_outbox.take()
    }

    fn take_process_watch(&mut self) -> Option<cranky_events::signals::ProcessWatch> {
        self.process_watch.take()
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

/// Calls the script function `name` with `args`, and with fewer of them, down to none, when the
/// script defines `name` for fewer parameters.
fn call_with_args(
    script: &mut RhaiScript<'_>,
    name: &str,
    args: &[ScriptArg],
) -> Result<(), Box<EvalAltResult>> {
    let (engine, scope, ast) = script.parts();
    let mut result = Ok(());
    for count in (0..=args.len()).rev() {
        let values: Vec<Dynamic> = args.iter().take(count).map(to_dynamic).collect();
        result = engine
            .call_fn::<Dynamic>(scope, ast, name, values)
            .map(|_| ());
        if !matches!(&result, Err(error) if matches!(**error, EvalAltResult::ErrorFunctionNotFound(..)))
        {
            break;
        }
    }
    result
}

/// The Rhai value of a script argument.
fn to_dynamic(arg: &ScriptArg) -> Dynamic {
    match arg {
        ScriptArg::Text(text) => Dynamic::from(text.clone()),
        ScriptArg::Number(number) => Dynamic::from_float(*number),
        ScriptArg::Bound(value) => to_rhai_value(value),
    }
}

/// `Ok` when `error` only says the script defines no function `name`, as such a call does nothing;
/// otherwise the error, logged.
fn ignore_missing_function(
    error: &EvalAltResult,
    name: &cranky_primitives::FunctionName,
) -> Result<(), ModuleInitError> {
    if let EvalAltResult::ErrorFunctionNotFound(function_name, ..) = error
        && function_name == name.as_str()
    {
        return Ok(());
    }
    tracing::error!("Function call '{}' failed: {error}", name.as_str());
    Err(ModuleInitError::ScriptError(error.to_string()))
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

/// The node the script's `render` returned, or an empty flex, logged, when the call failed or
/// returned something that is no node.
fn node_from_render_output(output: Result<Dynamic, Box<EvalAltResult>>) -> VNode {
    match output {
        Ok(mut result) => {
            lower_sliders(&mut result);
            rhai::serde::from_dynamic::<VNode>(&result).unwrap_or_else(|error| {
                log_render_output_rejected(&error);
                empty_flex()
            })
        }
        Err(error) => {
            log_render_failed(&error);
            empty_flex()
        }
    }
}
