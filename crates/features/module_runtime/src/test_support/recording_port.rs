//! A module port that records every refresh, render and function call, and can queue what a script
//! would, for the tests of what the event loop does with them.

use crate::ports::{
    AnyModulePort, BarView, InitContext, LibraryRecord, ModuleInitError, RenderContext, ScriptArgs,
    ScriptError,
};
use cranky_config::domain::ModuleConfig;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_primitives::{FunctionName, MonitorId};
use cranky_render::vdom::domain::{BarCommand, ScriptValue, VNode};

/// What a `RecordingModulePort` was asked to do, in order.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PortLog {
    /// The signals of each `refresh`.
    refreshes: Vec<Vec<SignalKind>>,
    /// Each function called, with its arguments.
    calls: Vec<(String, Vec<String>)>,
    /// How many trees were rendered.
    renders: usize,
    /// How many times the monitors were read again without a refresh.
    syncs: usize,
    /// The monitor and bar of each render, in order.
    rendered: Vec<(MonitorId, BarView)>,
}

impl PortLog {
    /// The signals of each `refresh`, in order.
    #[must_use]
    pub fn refreshes(&self) -> &[Vec<SignalKind>] {
        &self.refreshes
    }

    /// Each function called with its arguments, in order.
    #[must_use]
    pub fn calls(&self) -> &[(String, Vec<String>)] {
        &self.calls
    }

    /// How many trees were rendered.
    #[must_use]
    pub const fn renders(&self) -> usize {
        self.renders
    }

    /// How many times the monitors were read again without a refresh.
    #[must_use]
    pub const fn syncs(&self) -> usize {
        self.syncs
    }

    /// The monitor and bar of each render, in order.
    #[must_use]
    pub fn rendered(&self) -> &[(MonitorId, BarView)] {
        &self.rendered
    }

    /// Hands over the recorded refreshes and forgets them.
    pub fn take_refreshes(&mut self) -> Vec<Vec<SignalKind>> {
        std::mem::take(&mut self.refreshes)
    }

    /// Hands over the recorded calls and forgets them.
    pub fn take_calls(&mut self) -> Vec<(String, Vec<String>)> {
        std::mem::take(&mut self.calls)
    }

    /// Starts counting renders from zero again, forgetting the monitor and bar of those so far.
    pub fn reset_renders(&mut self) {
        self.renders = 0;
        self.rendered.clear();
    }
}

/// The script call a `RecordingModulePort` makes fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailingCall {
    Refresh,
    Render,
}

/// A module port that renders `node`, subscribes to `subs` and records every refresh, render
/// and function call in its shared log; its calls fail once `failing_calls` was called.
#[derive(Debug)]
pub struct RecordingModulePort {
    node: VNode,
    subs: Vec<SignalKind>,
    log: std::sync::Arc<std::sync::Mutex<PortLog>>,
    call_error: Option<String>,
    failing: Option<FailingCall>,
    queued_bars: Vec<BarCommand>,
    queued_brightness: Vec<cranky_events::state::brightness::BrightnessRequest>,
    queued_audio: Vec<cranky_events::state::audio::AudioRequest>,
    queued_notifications: Vec<cranky_events::state::notifications::NotificationRequest>,
    queued_process_watch: Option<cranky_events::signals::ProcessWatch>,
    queued_mpris: Vec<cranky_events::state::mpris::MprisControl>,
    queued_position_watch: Option<cranky_events::signals::PositionWatch>,
    queued_menu: Option<cranky_events::state::systray::MenuRequest>,
    libraries: LibraryRecord,
}

impl RecordingModulePort {
    /// A port that renders `node`, subscribes to `subs` and starts with an empty log.
    #[must_use]
    pub fn new(node: VNode, subs: Vec<SignalKind>) -> Self {
        Self {
            node,
            subs,
            log: std::sync::Arc::default(),
            call_error: None,
            failing: None,
            queued_bars: Vec::new(),
            queued_brightness: Vec::new(),
            queued_audio: Vec::new(),
            queued_notifications: Vec::new(),
            queued_process_watch: None,
            queued_mpris: Vec::new(),
            queued_position_watch: None,
            queued_menu: None,
            libraries: LibraryRecord::default(),
        }
    }

    /// Makes `record` the port's library record, so that what is declared in it later is seen
    /// as libraries loaded late.
    #[must_use]
    pub fn recording_libraries(mut self, record: LibraryRecord) -> Self {
        self.libraries = record;
        self
    }

    /// Makes the script hold `commands` as if it had queued them with `sys.bar`; the next
    /// `take_bar_commands` hands them over.
    #[must_use]
    pub fn queueing_bars(mut self, commands: Vec<BarCommand>) -> Self {
        self.queued_bars = commands;
        self
    }

    /// Makes the script hold `requests` as if it had queued them with `sys.audio`; the next
    /// `take_audio_requests` hands them over.
    #[must_use]
    pub fn queueing_audio(
        mut self,
        requests: Vec<cranky_events::state::audio::AudioRequest>,
    ) -> Self {
        self.queued_audio = requests;
        self
    }

    /// Makes the script hold `requests` as if it had queued them with `sys.notifications`; the
    /// next `take_notification_requests` hands them over.
    #[must_use]
    pub fn queueing_notifications(
        mut self,
        requests: Vec<cranky_events::state::notifications::NotificationRequest>,
    ) -> Self {
        self.queued_notifications = requests;
        self
    }

    /// Makes the script hold `request` as if it had queued it with `sys.systray`; the next
    /// `take_menu_request` hands it over.
    #[must_use]
    pub const fn queueing_menu(
        mut self,
        request: cranky_events::state::systray::MenuRequest,
    ) -> Self {
        self.queued_menu = Some(request);
        self
    }

    /// Makes the script hold `requests` as if it had queued them with `sys.brightness`; the next
    /// `take_brightness_requests` hands them over.
    #[must_use]
    pub fn queueing_brightness(
        mut self,
        requests: Vec<cranky_events::state::brightness::BrightnessRequest>,
    ) -> Self {
        self.queued_brightness = requests;
        self
    }

    /// Makes the script hold `watching` as if it had called `sys.metrics.watch_processes`; the
    /// next `take_process_watch` hands it over.
    #[must_use]
    pub const fn watching_processes(
        mut self,
        watching: cranky_events::signals::ProcessWatch,
    ) -> Self {
        self.queued_process_watch = Some(watching);
        self
    }

    /// Makes the script hold `controls` as if it had queued them with `sys.mpris`; the next
    /// `take_mpris_controls` hands them over.
    #[must_use]
    pub fn queueing_mpris(
        mut self,
        controls: Vec<cranky_events::state::mpris::MprisControl>,
    ) -> Self {
        self.queued_mpris = controls;
        self
    }

    /// Makes the script hold `watching` as if it had called `sys.mpris.watch_position`; the next
    /// `take_position_watch` hands it over.
    #[must_use]
    pub const fn watching_positions(
        mut self,
        watching: cranky_events::signals::PositionWatch,
    ) -> Self {
        self.queued_position_watch = Some(watching);
        self
    }

    /// Makes every function call fail with a script error reading `message`.
    #[must_use]
    pub fn failing_calls(mut self, message: &str) -> Self {
        self.call_error = Some(message.to_string());
        self
    }

    /// Makes every `try_refresh` fail, after it is logged.
    #[must_use]
    pub const fn failing_refreshes(mut self) -> Self {
        self.failing = Some(FailingCall::Refresh);
        self
    }

    /// Makes every `try_render` fail, after it is logged.
    #[must_use]
    pub const fn failing_renders(mut self) -> Self {
        self.failing = Some(FailingCall::Render);
        self
    }

    /// The log the port keeps recording into after it is moved into an event loop.
    #[must_use]
    pub fn log(&self) -> std::sync::Arc<std::sync::Mutex<PortLog>> {
        self.log.clone()
    }
}

impl AnyModulePort for RecordingModulePort {
    fn init(
        &mut self,
        _config: &ModuleConfig,
        _ctx: &InitContext<'_>,
    ) -> Result<(), ModuleInitError> {
        Ok(())
    }

    fn library_record(&self) -> LibraryRecord {
        self.libraries.clone()
    }

    fn subscriptions(&self) -> &[SignalKind] {
        &self.subs
    }

    fn styles(&self) -> &[cranky_render::styling::domain::StyleSheetName] {
        &[]
    }

    fn try_refresh(&mut self, _hub: &SignalHub, signals: &[SignalKind]) -> Result<(), ScriptError> {
        locked(&self.log).refreshes.push(signals.to_vec());
        if self.failing == Some(FailingCall::Refresh) {
            return Err(ScriptError);
        }
        Ok(())
    }

    fn sync_monitors(&mut self, _hub: &SignalHub) {
        let mut log = locked(&self.log);
        log.syncs = log.syncs.saturating_add(1);
    }

    fn try_render(&self, ctx: &RenderContext<'_>) -> Result<VNode, ScriptError> {
        let mut log = locked(&self.log);
        log.renders = log.renders.saturating_add(1);
        log.rendered
            .push((ctx.monitor().clone(), ctx.bar().clone()));
        drop(log);
        if self.failing == Some(FailingCall::Render) {
            return Err(ScriptError);
        }
        Ok(self.node.clone())
    }

    fn call_function_with_args(
        &mut self,
        name: &FunctionName,
        args: &ScriptArgs,
    ) -> Result<(), ModuleInitError> {
        record_call(&self.log, name, args);
        self.call_error
            .clone()
            .map_or(Ok(()), |message| Err(ModuleInitError::ScriptError(message)))
    }

    fn take_bar_commands(&mut self) -> Vec<BarCommand> {
        std::mem::take(&mut self.queued_bars)
    }

    fn take_audio_requests(&mut self) -> Vec<cranky_events::state::audio::AudioRequest> {
        std::mem::take(&mut self.queued_audio)
    }

    fn take_notification_requests(
        &mut self,
    ) -> Vec<cranky_events::state::notifications::NotificationRequest> {
        std::mem::take(&mut self.queued_notifications)
    }

    fn take_brightness_requests(
        &mut self,
    ) -> Vec<cranky_events::state::brightness::BrightnessRequest> {
        std::mem::take(&mut self.queued_brightness)
    }

    fn take_process_watch(&mut self) -> Option<cranky_events::signals::ProcessWatch> {
        self.queued_process_watch.take()
    }

    fn take_mpris_controls(&mut self) -> Vec<cranky_events::state::mpris::MprisControl> {
        std::mem::take(&mut self.queued_mpris)
    }

    fn take_menu_request(&mut self) -> Option<cranky_events::state::systray::MenuRequest> {
        self.queued_menu.take()
    }

    fn take_position_watch(&mut self) -> Option<cranky_events::signals::PositionWatch> {
        self.queued_position_watch.take()
    }
}

/// Records in `log` the call of `name` with `args`: the context as `key=value` pairs in key
/// order, such as `event=click,monitor=DP-1`, then each bound value in its debug form.
fn record_call(log: &std::sync::Mutex<PortLog>, name: &FunctionName, args: &ScriptArgs) {
    let ScriptValue::Map(fields) = args.ctx().to_value() else {
        return;
    };
    let ctx = fields
        .iter()
        .map(|(key, value)| match value {
            ScriptValue::Text(text) => format!("{key}={text}"),
            ScriptValue::Number(number) => format!("{key}={}", number.value()),
            other => format!("{key}={other:?}"),
        })
        .collect::<Vec<_>>()
        .join(",");
    let recorded = std::iter::once(ctx)
        .chain(args.bound().iter().map(|value| format!("{value:?}")))
        .collect();
    locked(log)
        .calls
        .push((name.as_str().to_string(), recorded));
}

/// The guard of `log`, even when a holder panicked: a log stays readable across a panic.
fn locked(log: &std::sync::Mutex<PortLog>) -> std::sync::MutexGuard<'_, PortLog> {
    log.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
