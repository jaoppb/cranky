//! The `AnyModulePort` implementation of a Rhai module.
//!
//! It also holds the steps of its render: the monitor it gets, and the node its output becomes, or
//! the empty node when that fails.
use super::api::RhaiScript;
use super::bar::set_bar;
use super::helpers::monitor_info_to_rhai_map;
use super::metadata::{evaluate_metadata, setup_config_maps};
use super::module::RhaiModule;
use super::sync::RhaiStateSynchronizer;
use cranky_config::domain::ModuleConfig;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::ports::{AnyModulePort, InitContext, ModuleInitError, RenderContext};
use cranky_primitives::{MonitorId, ScriptMonitorInfo};
use cranky_render::vdom::domain::{ElementSelectors, Interactions, VNode};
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
        args: &[&str],
    ) -> Result<(), ModuleInitError> {
        let res = {
            let (mut scope, engine) = self.locked_state();
            let mut script = RhaiScript::new(&engine, &mut scope, &self.ast);
            let call_res =
                call_with_first_argument(&mut script, name.as_str(), args.first().copied());
            drop(scope);
            drop(engine);
            call_res
        };

        res.or_else(|error| ignore_missing_function(&error, name))
    }

    fn take_bar_commands(&mut self) -> Vec<cranky_render::vdom::domain::BarCommand> {
        self.bar_outbox.take()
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

/// Calls the script function `name` with `first_arg` as a string when given, and without
/// arguments when there is none or the script defines `name` only without one.
fn call_with_first_argument(
    script: &mut RhaiScript<'_>,
    name: &str,
    first_arg: Option<&str>,
) -> Result<(), Box<EvalAltResult>> {
    let (engine, scope, ast) = script.parts();
    let Some(first_arg) = first_arg else {
        return engine.call_fn::<Dynamic>(scope, ast, name, ()).map(|_| ());
    };
    match engine.call_fn::<Dynamic>(scope, ast, name, (first_arg.to_string(),)) {
        Ok(_) => Ok(()),
        Err(error) if matches!(*error, EvalAltResult::ErrorFunctionNotFound(..)) => {
            engine.call_fn::<Dynamic>(scope, ast, name, ()).map(|_| ())
        }
        Err(error) => Err(error),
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
        self.cached_monitors
            .iter()
            .find(|monitor_info| monitor_info.id() == monitor)
            .cloned()
            .unwrap_or_else(|| ScriptMonitorInfo::from_id(monitor))
    }
}

/// The node the script's `render` returned, or an empty flex, logged, when the call failed or
/// returned something that is no node.
fn node_from_render_output(output: Result<Dynamic, Box<EvalAltResult>>) -> VNode {
    match output {
        Ok(result) => rhai::serde::from_dynamic::<VNode>(&result).unwrap_or_else(|error| {
            log_render_output_rejected(&error);
            empty_flex()
        }),
        Err(error) => {
            log_render_failed(&error);
            empty_flex()
        }
    }
}

/// The node a module renders when its script produced none: an empty flex.
fn empty_flex() -> VNode {
    VNode::new_flex(vec![], ElementSelectors::default(), Interactions::default())
}
