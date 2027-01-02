use super::cursor::surface_tree;
use super::runner::EventLoop;
use crate::domain::pointer_handler::{PointerOutcome, PointerTarget};
use crate::domain::stats::{ScriptErrorKind, Stage};
use crate::domain::{PointerAction, PointerHandler};
use crate::ports::{LayoutEventSender, ModuleInitError, ScriptArgs, ScriptCtx};
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_events::core::{InteractionEvent, PointerEvent, SurfaceKind, SurfaceLifecycleEvent};
use cranky_primitives::{FunctionName, ModuleId, MonitorId};
use cranky_render::layout_engine::domain::DisplayCommandSender;
use cranky_render::vdom::domain::{ScriptCall, UiCommand, UiCommandSender};

impl<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> EventLoop<F, LS, DS, US>
{
    /// Handles one interaction on `monitor_id` and tells whether the module must be rendered
    /// again.
    pub(super) fn handle_interaction(
        &mut self,
        monitor_id: &MonitorId,
        interaction: InteractionEvent,
    ) -> bool {
        match interaction {
            InteractionEvent::Pointer(pointer_event) => {
                self.handle_pointer_event(monitor_id, &pointer_event)
            }
            InteractionEvent::Lifecycle(lifecycle_event) => {
                self.handle_lifecycle_event(monitor_id, lifecycle_event)
            }
        }
    }

    pub(super) fn handle_pointer_event(
        &mut self,
        monitor_id: &MonitorId,
        event: &PointerEvent,
    ) -> bool {
        let ctx_id = self.ctx.id();
        tracing::debug!(
            module = %ctx_id,
            monitor = %monitor_id,
            event = ?event,
            "Received pointer event in module actor"
        );

        // Followed even without a tree yet, which the next render gives a cursor.
        self.pointer_handler.cursor.track(monitor_id, event);
        let Some(outcome) = self.pointer_outcome(monitor_id, event) else {
            log_no_render_tree(ctx_id, monitor_id);
            return false;
        };
        self.apply_outcome(&outcome)
    }

    /// Runs what a pointer event asked for, and then asks for its cursor unless a render follows,
    /// which asks itself, against the tree it lays out.
    fn apply_outcome(&mut self, outcome: &PointerOutcome) -> bool {
        let mut renders = self.execute_outcome(outcome);
        if let Some(wheel) = outcome.box_scroll() {
            renders |= self.scroll_box(wheel);
        }
        if !renders {
            self.refresh_cursor();
        }
        renders
    }

    /// Handles `event` against the tree of the surface it happened on, on `monitor_id`; `None`
    /// when that surface has no tree there.
    fn pointer_outcome(
        &mut self,
        monitor_id: &MonitorId,
        event: &PointerEvent,
    ) -> Option<PointerOutcome> {
        let render_tree = surface_tree(
            (
                &self.render_pipeline,
                &self.popup_render_trees,
                &self.panel_render_trees,
            ),
            (monitor_id, event.surface()),
        )?;
        let target = PointerTarget::new(monitor_id, render_tree);
        Some(self.pointer_handler.handle_event(event, target))
    }

    pub(super) fn handle_lifecycle_event(
        &mut self,
        monitor_id: &MonitorId,
        event: SurfaceLifecycleEvent,
    ) -> bool {
        tracing::debug!(
            module = %self.ctx.id(),
            monitor = %monitor_id,
            ?event,
            "Received surface lifecycle event in module actor"
        );
        self.forget_dismissed_tree(monitor_id, event);
        let outcome = PointerHandler::handle_dismissal(event, monitor_id);
        self.execute_outcome(&outcome)
    }

    /// Forgets the tree of the floating surface `event` dismissed on `monitor_id`.
    fn forget_dismissed_tree(&mut self, monitor_id: &MonitorId, event: SurfaceLifecycleEvent) {
        let (trees, surface) = match event {
            SurfaceLifecycleEvent::PopupDismissed => {
                (&mut self.popup_render_trees, SurfaceKind::Popup)
            }
            SurfaceLifecycleEvent::PanelDismissed => {
                (&mut self.panel_render_trees, SurfaceKind::Panel)
            }
        };
        trees.remove(monitor_id);
        self.pointer_handler.scrolls.forget((monitor_id, surface));
    }

    /// Runs `outcome`'s actions in order, refreshes the script once if any call ran, and tells
    /// whether the module must be rendered again.
    fn execute_outcome(&mut self, outcome: &PointerOutcome) -> bool {
        let mut changed = false;
        for action in outcome.actions() {
            changed |= self.execute_action(action);
        }
        if changed {
            let subs = self.port.subscriptions().to_vec();
            self.refresh_port(&subs);
        }
        changed || outcome.has_state_changed()
    }

    /// Runs one pointer action: calls the script function, or sends the command to the UI; true
    /// when a script function ran.
    fn execute_action(&mut self, action: &PointerAction) -> bool {
        match action {
            PointerAction::CallFunction(call, mon_id) => {
                self.call_script_function(call, mon_id.as_ref())
            }
            PointerAction::DismissCall(function, monitor) => {
                let args = ScriptArgs::new(ScriptCtx::dismiss(monitor), &[]);
                self.call_script(function, &args)
            }
            PointerAction::ScrollCall(call) => self.call_script(call.function(), &call.args()),
            PointerAction::SliderCall(call) => self.call_script(call.function(), &call.args()),
            PointerAction::SendUi(cmd) => {
                self.ctx.ui_sender().send_ui_command(cmd.clone());
                false
            }
            PointerAction::SendBar(command) => {
                let origin = self.ctx.id();
                let request = UiCommand::Bar {
                    command: command.clone(),
                    origin,
                };
                self.ctx.ui_sender().send_ui_command(request);
                false
            }
        }
    }

    /// Calls the function of `call` with a click context for the monitor, when there is one, and
    /// then its bound values; true when it ran, false when it failed, which is logged.
    fn call_script_function(&mut self, call: &ScriptCall, mon_id: Option<&MonitorId>) -> bool {
        let args = ScriptArgs::new(ScriptCtx::click(mon_id), call.bound());
        self.call_script(call.function(), &args)
    }

    /// Calls the script function `func_name` with `args`; true when it ran, false when it failed,
    /// which is logged.
    fn call_script(&mut self, func_name: &FunctionName, args: &ScriptArgs) -> bool {
        let stage = self.ctx.stats().enter(Stage::Callback);
        let res = self.port.call_function_with_args(func_name, args);
        drop(stage);
        self.send_bar_commands();
        let Err(error) = res else {
            return true;
        };
        self.ctx
            .stats()
            .record_script_error(ScriptErrorKind::Callback);
        log_script_call_failed(self.ctx.id(), func_name, &error);
        false
    }
}

/// Logs a pointer event module `ctx_id` received on `monitor_id` for a surface it has no tree
/// for.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_no_render_tree(ctx_id: ModuleId, monitor_id: &MonitorId) {
    tracing::warn!(
        module = %ctx_id,
        monitor = %monitor_id,
        "Received pointer event but no render tree found for monitor"
    );
}

/// Logs a script call `func_name` of module `ctx_id` that failed with `error`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_script_call_failed(ctx_id: ModuleId, func_name: &FunctionName, error: &ModuleInitError) {
    tracing::error!(
        module = %ctx_id,
        func = %func_name,
        "ScriptCall failed: {error}"
    );
}

#[cfg(test)]
mod tests {
    use super::super::tests::fixture::{hub_with_dp1, wired_event_loop};
    use crate::domain::Change;
    use crate::domain::PointerAction;
    use crate::domain::pointer_handler::PointerOutcome;
    use crate::test_support::{PortLog, RecordingModulePort};
    use cranky_events::signals::SignalKind;
    use cranky_events::state::notifications::{Invocation, NotificationRequest};
    use cranky_primitives::{FunctionName, MonitorId};
    use cranky_render::vdom::domain::ScriptCall;
    use cranky_render::vdom::domain::{
        BarCommand, BarMonitors, BarVerb, ElementSelectors, Interactions, ScriptValue, UiCommand,
        VNode,
    };
    use futures_util::FutureExt;

    /// A call that names no monitor runs the script function with a context without `monitor`.
    #[test]
    fn a_call_with_no_monitor_runs_the_function_with_a_context_without_one() {
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let port = RecordingModulePort::new(rect, vec![]);
        let log = port.log();
        let (mut event_loop, _wiring) = wired_event_loop(port, hub_with_dp1(1.0));
        let reset = PointerAction::CallFunction(FunctionName::new("reset").into(), None);
        let outcome = PointerOutcome::new(vec![reset], Change::Unchanged);

        assert!(event_loop.execute_outcome(&outcome));
        let calls = log.lock().unwrap().take_calls();
        assert_eq!(
            calls,
            [("reset".to_string(), vec!["event=click".to_string()])]
        );
    }

    /// A click's call receives the context with the monitor it happened on before the values
    /// bound to it.
    #[test]
    fn a_call_gets_its_context_before_its_bound_values() {
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let port = RecordingModulePort::new(rect, vec![]);
        let log = port.log();
        let (mut event_loop, _wiring) = wired_event_loop(port, hub_with_dp1(1.0));
        let bound = vec![ScriptValue::Text("eDP-1".to_owned()), ScriptValue::Nil];
        let call = ScriptCall::with_bound(FunctionName::new("pick"), bound);
        let action = PointerAction::CallFunction(call, Some(dp1()));
        let outcome = PointerOutcome::new(vec![action], Change::Unchanged);

        assert!(event_loop.execute_outcome(&outcome));
        let calls = log.lock().unwrap().take_calls();
        let args = vec![
            "event=click,monitor=DP-1".to_string(),
            "Text(\"eDP-1\")".to_string(),
            "Nil".to_string(),
        ];
        assert_eq!(calls, [("pick".to_string(), args)]);
    }

    /// Every call of an outcome runs in order, with its monitor in the context when it has one, and
    /// the script is refreshed once after them all.
    #[test]
    fn the_calls_of_an_outcome_run_in_order_then_refresh_the_script_once() {
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let port = RecordingModulePort::new(rect, vec![SignalKind::Time]);
        let log = port.log();
        let (mut event_loop, _wiring) = wired_event_loop(port, hub_with_dp1(1.0));
        let open = PointerAction::CallFunction(FunctionName::new("open").into(), Some(dp1()));
        let close = PointerAction::CallFunction(FunctionName::new("close").into(), None);
        let outcome = PointerOutcome::new(vec![open, close], Change::Unchanged);

        assert!(event_loop.execute_outcome(&outcome));
        let log = std::mem::take(&mut *log.lock().unwrap());
        let open_call = (
            "open".to_string(),
            vec!["event=click,monitor=DP-1".to_string()],
        );
        let close_call = ("close".to_string(), vec!["event=click".to_string()]);
        assert_eq!(log.calls(), [open_call, close_call]);
        assert_eq!(log.refreshes(), [vec![SignalKind::Time]]);
    }

    /// An outcome that only sends to the UI asks for a render only when the pointer state
    /// changed, and never refreshes the script.
    #[test]
    fn an_outcome_without_calls_renders_only_on_a_pointer_state_change() {
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let port = RecordingModulePort::new(rect, vec![]);
        let log = port.log();
        let (mut event_loop, wiring) = wired_event_loop(port, hub_with_dp1(1.0));
        let exec = || PointerAction::SendUi(exec_command());

        let unchanged = PointerOutcome::new(vec![exec()], Change::Unchanged);
        assert!(!event_loop.execute_outcome(&unchanged));
        let changed = PointerOutcome::new(vec![exec()], Change::Changed);
        assert!(event_loop.execute_outcome(&changed));

        let sent: Vec<UiCommand> = wiring.sent.ui_commands.try_iter().collect();
        assert_eq!(sent, [exec_command(), exec_command()]);
        assert_eq!(*log.lock().unwrap(), PortLog::default());
    }

    /// A click action on a bar is sent to the app as this module's command.
    #[test]
    fn a_bar_action_is_sent_with_this_module_as_its_origin() {
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let (mut event_loop, wiring) =
            wired_event_loop(RecordingModulePort::new(rect, vec![]), hub_with_dp1(1.0));
        let command = BarCommand::new(BarVerb::Toggle, "quick".into(), None);
        let action = PointerAction::SendBar(command.clone());

        event_loop.execute_outcome(&PointerOutcome::new(vec![action], Change::Unchanged));

        let origin = event_loop.ctx.id();
        let sent: Vec<UiCommand> = wiring.sent.ui_commands.try_iter().collect();
        assert_eq!(sent, [UiCommand::Bar { command, origin }]);
    }

    /// The bars a script queued while a function ran, or while it refreshed, reach the app.
    #[test]
    fn the_bar_commands_a_script_queued_are_sent_after_a_call_and_after_a_refresh() {
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let hide = BarCommand::new(BarVerb::Hide, "quick".into(), Some(BarMonitors::All));
        let port = RecordingModulePort::new(rect, vec![]).queueing_bars(vec![hide.clone()]);
        let (mut event_loop, wiring) = wired_event_loop(port, hub_with_dp1(1.0));
        let call = PointerAction::CallFunction(FunctionName::new("pick").into(), None);

        event_loop.execute_outcome(&PointerOutcome::new(vec![call], Change::Unchanged));
        event_loop.refresh_port(&[]);

        let origin = event_loop.ctx.id();
        let sent: Vec<UiCommand> = wiring.sent.ui_commands.try_iter().collect();
        assert_eq!(
            sent,
            [UiCommand::Bar {
                command: hide,
                origin
            }]
        );
    }

    /// A close a script asked for with `sys.systray` while a function ran, or while it
    /// refreshed, reaches the app once.
    #[test]
    fn the_menu_request_a_script_queued_is_sent_to_the_app_once() {
        use cranky_events::state::systray::MenuRequest;
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let port = RecordingModulePort::new(rect, vec![]).queueing_menu(MenuRequest::Close);
        let (mut event_loop, wiring) = wired_event_loop(port, hub_with_dp1(1.0));
        let call = PointerAction::CallFunction(FunctionName::new("pick").into(), None);

        event_loop.execute_outcome(&PointerOutcome::new(vec![call], Change::Unchanged));
        event_loop.refresh_port(&[]);

        let sent: Vec<UiCommand> = wiring.sent.ui_commands.try_iter().collect();
        assert_eq!(sent, [UiCommand::SystrayMenu(MenuRequest::Close)]);
    }

    /// The brightness a script queued while a function ran, or while it refreshed, reaches the
    /// hub's request channel, once.
    #[test]
    fn the_brightness_requests_a_script_queued_reach_the_hub_after_a_call_and_a_refresh() {
        use cranky_events::state::brightness::{BrightnessChange, BrightnessRequest};
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let request = BrightnessRequest::new("eDP-1", BrightnessChange::Step(5));
        let port =
            RecordingModulePort::new(rect, vec![]).queueing_brightness(vec![request.clone()]);
        let hub = hub_with_dp1(1.0);
        let mut requests = hub
            .take_brightness_requests()
            .expect("the requests channel");
        let (mut event_loop, _wiring) = wired_event_loop(port, hub);
        let call = PointerAction::CallFunction(FunctionName::new("pick").into(), None);

        event_loop.execute_outcome(&PointerOutcome::new(vec![call], Change::Unchanged));
        event_loop.refresh_port(&[]);

        assert_eq!(requests.try_recv().ok(), Some(request));
        assert!(requests.try_recv().is_err());
    }

    /// The audio requests a script queued while a function ran, or while it refreshed, reach
    /// the hub's request channel, once.
    #[test]
    fn the_audio_requests_a_script_queued_reach_the_hub_after_a_call_and_a_refresh() {
        use cranky_events::state::audio::{AudioChange, AudioRequest, AudioTarget};
        use futures_util::FutureExt;
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let request = AudioRequest::new(AudioTarget::Sink, AudioChange::ToggleMute);
        let port = RecordingModulePort::new(rect, vec![]).queueing_audio(vec![request]);
        let hub = hub_with_dp1(1.0);
        let mut requests = hub
            .audio_requests()
            .borrow()
            .now_or_never()
            .expect("the requests channel");
        let (mut event_loop, _wiring) = wired_event_loop(port, hub);
        let call = PointerAction::CallFunction(FunctionName::new("pick").into(), None);

        event_loop.execute_outcome(&PointerOutcome::new(vec![call], Change::Unchanged));
        event_loop.refresh_port(&[]);

        assert_eq!(requests.recv().now_or_never(), Some(Some(request)));
        assert!(requests.recv().now_or_never().is_none());
        drop(requests);
    }

    /// A script that asks to watch processes while a function runs reaches the hub as this
    /// module, once, and asking to stop removes it again.
    #[test]
    fn a_script_watching_processes_reaches_the_hub_as_this_module() {
        use cranky_events::signals::ProcessWatch;
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let port = RecordingModulePort::new(rect, vec![]).watching_processes(ProcessWatch::Start);
        let hub = hub_with_dp1(1.0);
        let watchers = hub.process_watchers_rx();
        let (mut event_loop, _wiring) = wired_event_loop(port, hub.clone());
        assert!(watchers.borrow().is_empty());

        event_loop.refresh_port(&[]);

        assert_eq!(watchers.borrow().len(), 1);
        hub.watch_processes(cranky_primitives::ModuleId::new(42), ProcessWatch::Stop);
        assert!(watchers.borrow().is_empty());
    }

    /// The requests of a script that keep their order with an action, and those that do not.
    fn asked_of_notifications() -> ([NotificationRequest; 3], [NotificationRequest; 2]) {
        let invoke = Invocation::new(7, "reply".into());
        let through_the_app = [
            NotificationRequest::Invoke(invoke),
            NotificationRequest::Dismiss(7),
            NotificationRequest::Clear,
        ];
        let direct = [
            NotificationRequest::ToggleDnd,
            NotificationRequest::MarkRead,
        ];
        (through_the_app, direct)
    }

    /// Of the notification requests a script queued, the ones that keep their order with an
    /// action go to the app and the others straight to the hub, each once.
    #[test]
    fn the_notification_requests_a_script_queued_go_through_the_app_or_to_the_hub() {
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let (through_the_app, direct) = asked_of_notifications();
        let requests = [through_the_app.as_slice(), &direct].concat();
        let port = RecordingModulePort::new(rect, vec![]).queueing_notifications(requests);
        let hub = hub_with_dp1(1.0);
        let mut loan = cranky_test_utils::block_on(hub.notification_requests().borrow());
        let (mut event_loop, wiring) = wired_event_loop(port, hub);
        let call = PointerAction::CallFunction(FunctionName::new("pick").into(), None);

        event_loop.execute_outcome(&PointerOutcome::new(vec![call], Change::Unchanged));
        event_loop.refresh_port(&[]);

        let sent: Vec<UiCommand> = wiring.sent.ui_commands.try_iter().collect();
        assert_eq!(sent, through_the_app.map(UiCommand::Notifications));
        for request in direct {
            assert_eq!(loan.recv().now_or_never(), Some(Some(request)));
        }
        assert!(loan.recv().now_or_never().is_none());
        drop(loan);
    }

    /// The media player controls a script queued while a function ran, or while it refreshed,
    /// reach the app, once.
    #[test]
    fn the_mpris_controls_a_script_queued_are_sent_after_a_call_and_after_a_refresh() {
        use cranky_events::state::mpris::{MprisCommand, MprisControl, MprisNumber, PlayerName};
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let seek = MprisCommand::Seek(MprisNumber::new(10.0));
        let control = MprisControl::new(PlayerName::new("spotify"), seek);
        let port = RecordingModulePort::new(rect, vec![]).queueing_mpris(vec![control.clone()]);
        let (mut event_loop, wiring) = wired_event_loop(port, hub_with_dp1(1.0));
        let call = PointerAction::CallFunction(FunctionName::new("pick").into(), None);

        event_loop.execute_outcome(&PointerOutcome::new(vec![call], Change::Unchanged));
        event_loop.refresh_port(&[]);

        let sent: Vec<UiCommand> = wiring.sent.ui_commands.try_iter().collect();
        assert_eq!(sent, [UiCommand::Mpris(control)]);
    }

    /// A script that asks for the positions reaches the hub as this module, and asking to stop
    /// removes it again.
    #[test]
    fn a_script_watching_positions_reaches_the_hub_as_this_module() {
        use cranky_events::signals::PositionWatch;
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let port = RecordingModulePort::new(rect, vec![]).watching_positions(PositionWatch::Start);
        let hub = hub_with_dp1(1.0);
        let watchers = hub.position_watchers_rx();
        let (mut event_loop, _wiring) = wired_event_loop(port, hub.clone());
        assert!(watchers.borrow().is_empty());

        event_loop.refresh_port(&[]);

        let module = event_loop.ctx.id();
        assert_eq!(
            watchers.borrow().iter().copied().collect::<Vec<_>>(),
            [module]
        );
        hub.watch_positions(module, PositionWatch::Stop);
        assert!(watchers.borrow().is_empty());
    }

    /// The command the tests' `SendUi` actions carry.
    fn exec_command() -> UiCommand {
        UiCommand::Exec("notify-send hi".to_string())
    }

    fn dp1() -> MonitorId {
        MonitorId::new("DP-1")
    }

    /// A dismissed popup calls its function with a `dismiss` context for the monitor.
    #[test]
    fn a_dismissal_runs_its_function_with_a_dismiss_context() {
        let rect = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let port = RecordingModulePort::new(rect, vec![]);
        let log = port.log();
        let (mut event_loop, _wiring) = wired_event_loop(port, hub_with_dp1(1.0));
        let action = PointerAction::DismissCall(FunctionName::new("on_popup_dismiss"), dp1());
        let outcome = PointerOutcome::new(vec![action], Change::Unchanged);

        assert!(event_loop.execute_outcome(&outcome));
        let calls = log.lock().unwrap().take_calls();
        let args = vec!["event=dismiss,monitor=DP-1".to_string()];
        assert_eq!(calls, [("on_popup_dismiss".to_string(), args)]);
    }
}
