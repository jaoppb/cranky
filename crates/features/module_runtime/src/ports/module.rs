//! `AnyModulePort`, the one interface the runtime sees for a script module, whatever its engine.
use super::bar::{InitContext, RenderContext};
use super::errors::ModuleInitError;
use async_trait::async_trait;
use cranky_config::domain::ModuleConfig;
use cranky_events::signals::{SignalHub, SignalKind};

/// One argument the runtime passes to a script function it calls.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptArg {
    /// A string, such as a monitor id.
    Text(String),
    /// A real number, such as a scroll amount.
    Number(f64),
    /// A value the script bound to the call with `ui.action.call`.
    Bound(cranky_render::vdom::domain::ScriptValue),
}

impl ScriptArg {
    /// A text argument.
    #[must_use]
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    /// The arguments for the values a script bound to a call, in order.
    #[must_use]
    pub fn bound(values: &[cranky_render::vdom::domain::ScriptValue]) -> Vec<Self> {
        values.iter().cloned().map(Self::Bound).collect()
    }
}

/// The interface the runtime drives every script module through; the Lua and Rhai adapters both
/// implement it.
#[async_trait]
pub trait AnyModulePort: Send + Sync {
    /// Initialize module with configuration; `ctx` holds the whole configuration and the base bar
    /// the module sits in, which the script's `bar` describes outside of `render`.
    ///
    /// # Errors
    ///
    /// Returns `ModuleInitError` if module initialization fails.
    fn init(&mut self, config: &ModuleConfig, ctx: &InitContext<'_>)
    -> Result<(), ModuleInitError>;
    /// Signals whose changes wake this module; it is never refreshed for any other.
    fn subscriptions(&self) -> &[SignalKind];
    /// `DBus` signals this module wants delivered, from its `metadata()`; none by default.
    fn dbus_subscriptions(&self) -> &[cranky_dbus::domain::DBusSubscription] {
        &[]
    }
    /// Stylesheets this module's tree is styled with, as declared in its `metadata().styles`.
    fn styles(&self) -> &[cranky_render::styling::domain::StyleSheetName];
    /// Lets the script update its state from the hub after `changed_signals` fired.
    fn refresh(&mut self, hub: &SignalHub, changed_signals: &[SignalKind]);
    /// Builds the module's `VNode` tree for the monitor and bar `ctx` names, from the state the
    /// last `refresh` left; the script's `bar` describes `ctx`'s bar for the call.
    fn render(&self, ctx: &RenderContext<'_>) -> cranky_render::vdom::domain::VNode;

    /// Invoke a named function on the script. Used by `ScriptCall` click actions.
    /// Returns `Ok(())` if the function exists and ran successfully.
    ///
    /// # Errors
    ///
    /// Returns `ModuleInitError` if the function execution fails.
    fn call_function(
        &mut self,
        name: &cranky_primitives::FunctionName,
    ) -> Result<(), ModuleInitError> {
        self.call_function_with_args(name, &[])
    }

    /// Invoke a named function on the script with `args` (e.g. the monitor name). A script that
    /// defines the function without parameters is called without them.
    ///
    /// # Errors
    ///
    /// Returns `ModuleInitError` if the function execution fails.
    fn call_function_with_args(
        &mut self,
        name: &cranky_primitives::FunctionName,
        args: &[ScriptArg],
    ) -> Result<(), ModuleInitError>;

    /// The bar commands the script queued with `sys.bar` since the last call, in order, leaving
    /// the queue empty; the actor sends them to the app after each `refresh` and script call.
    fn take_bar_commands(&mut self) -> Vec<cranky_render::vdom::domain::BarCommand> {
        Vec::new()
    }

    /// The brightness requests the script queued with `sys.brightness` since the last call, in
    /// order, leaving the queue empty; the actor sends them to the hub after each `refresh` and
    /// script call.
    fn take_brightness_requests(
        &mut self,
    ) -> Vec<cranky_events::state::brightness::BrightnessRequest> {
        Vec::new()
    }

    /// Whether the script asked, with `sys.metrics.watch_processes`, for the top processes to be
    /// sampled or not since the last call, leaving none; the actor tells the hub after each
    /// `refresh` and script call.
    fn take_process_watch(&mut self) -> Option<cranky_events::signals::ProcessWatch> {
        None
    }
}
