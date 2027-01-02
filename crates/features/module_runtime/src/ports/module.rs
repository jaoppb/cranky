//! `AnyModulePort`, the one interface the runtime sees for a script module, whatever its engine.
use super::DeprecatedName;
use super::LibraryRecord;
use super::bar::{InitContext, RenderContext};
use super::errors::{ModuleInitError, ScriptError};
use async_trait::async_trait;
use cranky_config::domain::ModuleConfig;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_primitives::MonitorId;
use cranky_render::styling::domain::StyleSheetName;
use cranky_render::vdom::domain::{
    ElementSelectors, Interactions, ScriptNumber, ScriptValue, VNode,
};
use std::collections::BTreeMap;

/// The script function the runtime calls when a popup is dismissed on a monitor; the scripting
/// adapters close that monitor's `sys.popup` state when they see it.
pub const POPUP_DISMISS_FUNCTION: &str = "on_popup_dismiss";

/// What a script callback is told about the event that called it: the first argument of every
/// callback, a table in Lua and a map in Rhai with the same flat fields in both.
///
/// `event` is `"click"`, `"scroll"`, `"slider"` or `"dismiss"`; `monitor` is the monitor id and is
/// absent when the call has none; a scroll adds `axis` and `amount`, a slider `value` and `phase`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCtx {
    fields: BTreeMap<String, ScriptValue>,
}

impl ScriptCtx {
    /// A click on `monitor`, if the call has one.
    #[must_use]
    pub fn click(monitor: Option<&MonitorId>) -> Self {
        Self::event("click", monitor)
    }

    /// A popup or panel dismissed on `monitor`.
    #[must_use]
    pub fn dismiss(monitor: &MonitorId) -> Self {
        Self::event("dismiss", Some(monitor))
    }

    /// A wheel move on `monitor` along `axis` (`"horizontal"` or `"vertical"`) of `amount`.
    #[must_use]
    pub fn scroll(monitor: &MonitorId, axis: &str, amount: f64) -> Self {
        Self::event("scroll", Some(monitor))
            .with("axis", ScriptValue::Text(axis.to_owned()))
            .with("amount", number(amount))
    }

    /// A slider set to `value` on `monitor`, in the `phase` (`"drag"`, `"end"` or `"scroll"`).
    #[must_use]
    pub fn slider(monitor: &MonitorId, value: f64, phase: &str) -> Self {
        Self::event("slider", Some(monitor))
            .with("value", number(value))
            .with("phase", ScriptValue::Text(phase.to_owned()))
    }

    /// The field `name`, if the context has it.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&ScriptValue> {
        self.fields.get(name)
    }

    /// The context as the map both engines turn into a table.
    #[must_use]
    pub fn to_value(&self) -> ScriptValue {
        ScriptValue::Map(self.fields.clone())
    }

    fn event(event: &str, monitor: Option<&MonitorId>) -> Self {
        let ctx = Self {
            fields: BTreeMap::new(),
        }
        .with("event", ScriptValue::Text(event.to_owned()));
        match monitor {
            Some(monitor) => ctx.with("monitor", ScriptValue::Text(monitor.as_str().to_owned())),
            None => ctx,
        }
    }

    fn with(mut self, name: &str, value: ScriptValue) -> Self {
        self.fields.insert(name.to_owned(), value);
        self
    }
}

/// The node a module renders when its script produced none: an empty flex.
#[must_use]
pub fn empty_flex() -> VNode {
    VNode::new_flex(vec![], ElementSelectors::default(), Interactions::default())
}

/// A finite float as a script value, `nil` for one that is not finite.
fn number(value: f64) -> ScriptValue {
    ScriptNumber::new(value).map_or(ScriptValue::Nil, ScriptValue::Number)
}

/// Everything a script callback receives: the context first, then the values the script bound to
/// the call with `ui.action.call`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptArgs {
    ctx: ScriptCtx,
    bound: Vec<ScriptValue>,
}

impl ScriptArgs {
    /// The arguments for an event `ctx` and the `bound` values of the call.
    #[must_use]
    pub fn new(ctx: ScriptCtx, bound: &[ScriptValue]) -> Self {
        Self {
            ctx,
            bound: bound.to_vec(),
        }
    }

    /// The context, passed first.
    #[must_use]
    pub const fn ctx(&self) -> &ScriptCtx {
        &self.ctx
    }

    /// The bound values, passed after the context in the order they were bound.
    #[must_use]
    pub fn bound(&self) -> &[ScriptValue] {
        &self.bound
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
    /// The record of the libraries this module's script asks for with `require` or `import`,
    /// found or not, those that libraries ask for included. It keeps filling while the module
    /// runs; empty by default.
    fn library_record(&self) -> LibraryRecord {
        LibraryRecord::default()
    }
    /// The sheets the module is styled with, in cascade order: those the libraries it has
    /// loaded declare, then [`styles`](Self::styles). It grows with a library loaded late.
    fn style_sheets(&self) -> Vec<StyleSheetName> {
        self.library_record().sheets_with(self.styles())
    }
    /// The deprecated names the script and the libraries it has loaded use, sorted; none by
    /// default.
    fn deprecated_names(&self) -> Vec<DeprecatedName> {
        Vec::new()
    }
    /// Lets the script update its state from the hub after `changed_signals` fired.
    ///
    /// # Errors
    ///
    /// Returns `ScriptError` if the script's `refresh` failed; the adapter has logged why.
    fn try_refresh(
        &mut self,
        hub: &SignalHub,
        changed_signals: &[SignalKind],
    ) -> Result<(), ScriptError>;
    /// Re-reads the monitors from the hub, so the next render sees what they are now, without
    /// running the script's `refresh`; nothing by default.
    fn sync_monitors(&mut self, _hub: &SignalHub) {}
    /// Builds the module's `VNode` tree for the monitor and bar `ctx` names, from the state the
    /// last `refresh` left; the script's `bar` describes `ctx`'s bar for the call.
    ///
    /// # Errors
    ///
    /// Returns `ScriptError` if the script threw, or returned a tree the runtime rejects; the
    /// adapter has logged why.
    fn try_render(&self, ctx: &RenderContext<'_>) -> Result<VNode, ScriptError>;

    /// [`try_refresh`](Self::try_refresh) for a caller that does not count failures: one is
    /// dropped. The event loop never calls this, so every failure there is counted.
    fn refresh(&mut self, hub: &SignalHub, changed_signals: &[SignalKind]) {
        let _ = self.try_refresh(hub, changed_signals);
    }

    /// [`try_render`](Self::try_render) for a caller that does not count failures: a failed
    /// render is an empty flex. The event loop never calls this, so every failure there is
    /// counted.
    fn render(&self, ctx: &RenderContext<'_>) -> VNode {
        self.try_render(ctx).unwrap_or_else(|_| empty_flex())
    }

    /// Invoke a named function on the script with a click context and no bound values, which is
    /// what a callback taking only its `ctx` receives. Returns `Ok(())` if the function does not
    /// exist or ran successfully.
    ///
    /// # Errors
    ///
    /// Returns `ModuleInitError` if the function execution fails.
    fn call_function(
        &mut self,
        name: &cranky_primitives::FunctionName,
    ) -> Result<(), ModuleInitError> {
        self.call_function_with_args(name, &ScriptArgs::new(ScriptCtx::click(None), &[]))
    }

    /// Invoke a named function on the script with `args`: the event context, then the bound
    /// values. A function the script does not define is skipped; one defined for another number of
    /// parameters fails.
    ///
    /// # Errors
    ///
    /// Returns `ModuleInitError` if the function execution fails.
    fn call_function_with_args(
        &mut self,
        name: &cranky_primitives::FunctionName,
        args: &ScriptArgs,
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

    /// The audio requests the script queued with `sys.audio` since the last call, in order,
    /// leaving the queue empty; the actor sends them to the hub after each `refresh` and script
    /// call.
    fn take_audio_requests(&mut self) -> Vec<cranky_events::state::audio::AudioRequest> {
        Vec::new()
    }

    /// The notification requests the script queued with `sys.notifications` since the last call,
    /// in order, leaving the queue empty; the actor sends them to the hub after each `refresh`
    /// and script call.
    fn take_notification_requests(
        &mut self,
    ) -> Vec<cranky_events::state::notifications::NotificationRequest> {
        Vec::new()
    }

    /// What the script asked of the open tray menu with `sys.systray` since the last call,
    /// leaving none; the actor sends it to the app after each `refresh` and script call.
    fn take_menu_request(&mut self) -> Option<cranky_events::state::systray::MenuRequest> {
        None
    }

    /// Whether the script asked, with `sys.metrics.watch_processes`, for the top processes to be
    /// sampled or not since the last call, leaving none; the actor tells the hub after each
    /// `refresh` and script call.
    fn take_process_watch(&mut self) -> Option<cranky_events::signals::ProcessWatch> {
        None
    }

    /// The media player controls the script queued with `sys.mpris` since the last call, in
    /// order, leaving the queue empty; the actor sends them to the app after each `refresh` and
    /// script call.
    fn take_mpris_controls(&mut self) -> Vec<cranky_events::state::mpris::MprisControl> {
        Vec::new()
    }

    /// Whether the script asked, with `sys.mpris.watch_position`, for the playback positions to
    /// be polled or not since the last call, leaving none; the actor tells the hub after each
    /// `refresh` and script call.
    fn take_position_watch(&mut self) -> Option<cranky_events::signals::PositionWatch> {
        None
    }
}
