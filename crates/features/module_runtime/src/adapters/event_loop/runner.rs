//! The per-module actor: the event loop that waits on signal, layout and pointer events, and
//! the events that wake it, merged from those channels.
use super::dispatch::{Embedding, discover_monitors};
use super::monitor_sizes::{MonitorSizes, Redraw};
use super::process_watch::WatchRelease;
use crate::application::ModuleContext;
use crate::domain::stats::{ScriptErrorKind, Stage, StatsKey};
use crate::domain::{PointerHandler, RenderPipeline, RenderServices};
use crate::ports::{AnyModulePort, LayoutEventSender, OnScreenSize};
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_events::core::InboxMessage;
use cranky_events::signals::{BarSite, SignalKind, SurfaceSizesMap};
use cranky_events::state::notifications::NotificationRequest;
use cranky_primitives::geometry::Rect;
use cranky_primitives::{ModuleId, MonitorId};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::layout_engine::domain::{DisplayCommandSender, RenderNode};
use cranky_render::vdom::domain::{UiCommand, UiCommandSender};
use futures_util::StreamExt;
use futures_util::stream::{BoxStream, SelectAll};
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::sync::Arc;
use tokio::sync::watch::error::RecvError;

#[derive(Debug, PartialEq, Clone)]
pub(crate) enum EventLoopEvent {
    Signals(Vec<SignalKind>),
    /// A slider held after a drag or a scroll is due to show its data again.
    SliderHoldExpired,
    ModuleSizesChanged,
    SurfaceSizesChanged,
    MonitorSizesChanged,
    ImagesSettled,
    LayoutChanged,
    Interaction(MonitorId, cranky_events::core::InteractionEvent),
    Shutdown,
}

/// The watch channels the loop listens to besides the signals and its inbox.
pub(crate) struct Watches {
    /// The sizes the embedded child modules report.
    pub(crate) module_sizes:
        tokio::sync::watch::Receiver<HashMap<MonitorId, cranky_primitives::ChildSizesMap>>,
    /// The counter of the image store, which changes each time a load ends.
    pub(crate) images: tokio::sync::watch::Receiver<u64>,
    /// The size the compositor configured each surface to.
    pub(crate) surface_sizes: tokio::sync::watch::Receiver<SurfaceSizesMap>,
    /// The logical size of each monitor.
    pub(crate) monitor_sizes: tokio::sync::watch::Receiver<MonitorSizes>,
}

impl Watches {
    /// The event of the first of these channels to change.
    async fn next(&mut self) -> EventLoopEvent {
        tokio::select! {
            res = self.module_sizes.changed() => watch_event(res, EventLoopEvent::ModuleSizesChanged),
            res = self.images.changed() => watch_event(res, EventLoopEvent::ImagesSettled),
            res = self.surface_sizes.changed() => {
                watch_event(res, EventLoopEvent::SurfaceSizesChanged)
            }
            res = self.monitor_sizes.changed() => {
                watch_event(res, EventLoopEvent::MonitorSizesChanged)
            }
        }
    }
}

pub(crate) struct EventLoop<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> {
    pub(crate) port: Box<dyn AnyModulePort>,
    pub(crate) ctx: ModuleContext<LS, DS, US>,
    pub(crate) pointer_handler: PointerHandler,
    pub(crate) render_pipeline: RenderPipeline,
    pub(crate) services: RenderServices<F>,
    /// Also this module's dedup key for each floating kind: a display
    /// command is only ever sent when a fresh (anchor, layout) pair differs
    /// from what's cached here, so there's one cache per kind, not a
    /// hit-test copy and a separate "did it change" copy. The anchor is part
    /// of the key because a popup can be repositioned (a sibling's width
    /// shifting this module's x-offset) without its content changing at all.
    pub(crate) popup_render_trees: HashMap<MonitorId, (Option<Rect>, RenderNode)>,
    pub(crate) panel_render_trees: HashMap<MonitorId, (Option<Rect>, RenderNode)>,
    pub(crate) tooltip_render_trees: HashMap<MonitorId, (Option<Rect>, RenderNode)>,
    /// Whether the last render on each monitor had any child modules at all
    /// — lets `dispatch_outcome_layouts` send one final empty
    /// `ContainerLayoutsCalculated` on the render where the last child
    /// disappears, without spamming one on every render of a module that
    /// never has children.
    pub(crate) child_layouts_present: HashMap<MonitorId, bool>,
    /// The size the script's `surface` had at the last render on each monitor.
    pub(super) surface_sizes_used: HashMap<MonitorId, OnScreenSize>,
    /// The monitor sizes the script's list of monitors was last read with.
    pub(super) monitor_sizes_read: MonitorSizes,
}

impl<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> EventLoop<F, LS, DS, US>
{
    /// An event loop for `port` that has handled no pointer event and rendered no monitor yet.
    #[must_use]
    pub(crate) fn new(
        port: Box<dyn AnyModulePort>,
        ctx: ModuleContext<LS, DS, US>,
        services: RenderServices<F>,
    ) -> Self {
        let render_pipeline = RenderPipeline::new()
            .with_stats(Arc::clone(ctx.stats()))
            .with_label(ctx.key().map(|key| StatsKey::from(key).to_string()));
        Self {
            port,
            ctx,
            pointer_handler: PointerHandler::new(),
            render_pipeline,
            services,
            popup_render_trees: HashMap::new(),
            panel_render_trees: HashMap::new(),
            tooltip_render_trees: HashMap::new(),
            child_layouts_present: HashMap::new(),
            surface_sizes_used: HashMap::new(),
            monitor_sizes_read: HashMap::new(),
        }
    }

    pub(crate) fn discover_monitors<V>(&self, layouts: &HashMap<MonitorId, V>) -> Vec<MonitorId> {
        let seen: std::collections::HashSet<MonitorId>;
        let embedding = if self.ctx.parent_id().is_some() {
            seen = self
                .render_pipeline
                .render_trees()
                .keys()
                .cloned()
                .collect();
            Embedding::Embedded { seen: &seen }
        } else {
            Embedding::TopLevel
        };
        let outputs = self.ctx.monitors();
        discover_monitors(self.ctx.hub(), layouts, embedding)
            .into_iter()
            .filter(|monitor| outputs.accepts(monitor.as_str()))
            .collect()
    }

    pub(crate) async fn run(mut self) {
        let _release = WatchRelease::new(self.ctx.hub().clone(), self.ctx.id());
        let subs = self.port.subscriptions().to_vec();
        let mut events_stream = self.ctx.hub().subscribe_streams(&subs);
        let mut layout_engines: HashMap<MonitorId, TaffyLayoutAdapter> = HashMap::new();

        self.refresh_port(&subs);
        self.render_all_monitors(&mut layout_engines);

        let mut watches = Watches {
            module_sizes: self.ctx.hub().module_sizes_rx(),
            images: self.services.images.settled(),
            surface_sizes: self.ctx.hub().surface_sizes_rx(),
            monitor_sizes: self.ctx.hub().monitor_sizes_rx(),
        };

        loop {
            let event = self.poll_next_event(&mut events_stream, &mut watches).await;
            match self.apply_event(event, &subs) {
                ControlFlow::Break(()) => break,
                ControlFlow::Continue(redraw) => self.redraw(&mut layout_engines, &redraw),
            }
        }
    }

    /// Applies one polled event to the module: breaks on shutdown, and otherwise continues with
    /// where the module must be rendered again.
    fn apply_event(
        &mut self,
        event: EventLoopEvent,
        subs: &[SignalKind],
    ) -> ControlFlow<(), Redraw> {
        let should_render = match event {
            EventLoopEvent::Shutdown => return ControlFlow::Break(()),
            EventLoopEvent::MonitorSizesChanged => {
                return ControlFlow::Continue(self.follow_monitor_sizes());
            }
            EventLoopEvent::Signals(sigs) => self.refresh_for(&sigs),
            EventLoopEvent::ModuleSizesChanged => self.child_sizes_changed(),
            EventLoopEvent::SurfaceSizesChanged => self.surface_size_changed(),
            EventLoopEvent::SliderHoldExpired => self.expire_slider_holds(),
            EventLoopEvent::ImagesSettled => self.render_pipeline.waits_for_images(),
            EventLoopEvent::LayoutChanged => {
                self.refresh_port(subs);
                true
            }
            EventLoopEvent::Interaction(monitor_id, interaction) => {
                self.handle_interaction(&monitor_id, interaction)
            }
        };
        ControlFlow::Continue(Redraw::from(should_render))
    }

    /// Refreshes the script for `sigs`, if there are any, and tells whether it did.
    pub(super) fn refresh_for(&mut self, sigs: &[SignalKind]) -> bool {
        if sigs.is_empty() {
            return false;
        }
        self.pointer_handler.sliders.holds_mut().release_all();
        self.refresh_port(sigs);
        true
    }

    /// Lets go of the sliders held too long, and tells whether there was one.
    fn expire_slider_holds(&mut self) -> bool {
        let now = std::time::Instant::now();
        self.pointer_handler.sliders.holds_mut().expire(now)
    }

    /// Refreshes the script for `sigs`, then sends the bar commands it queued.
    pub(super) fn refresh_port(&mut self, sigs: &[SignalKind]) {
        self.ctx.stats().record_refresh(sigs);
        self.monitor_sizes_read = self.monitor_sizes_now();
        let stage = self.ctx.stats().enter(Stage::Refresh);
        let refreshed = self.port.try_refresh(self.ctx.hub(), sigs);
        drop(stage);
        if refreshed.is_err() {
            self.ctx
                .stats()
                .record_script_error(ScriptErrorKind::Refresh);
        }
        self.send_bar_commands();
    }

    /// Sends the app the bar commands the script queued, as this module.
    pub(super) fn send_bar_commands(&mut self) {
        let origin = self.ctx.id();
        for command in self.port.take_bar_commands() {
            let request = UiCommand::Bar { command, origin };
            self.ctx.ui_sender().send_ui_command(request);
        }
        for request in self.port.take_brightness_requests() {
            self.ctx.hub().request_brightness(request);
        }
        for request in self.port.take_audio_requests() {
            self.ctx.hub().request_audio(request);
        }
        for request in self.port.take_notification_requests() {
            self.send_notification_request(request);
        }
        if let Some(watching) = self.port.take_process_watch() {
            self.ctx.hub().watch_processes(self.ctx.id(), watching);
        }
        self.send_menu_request();
        self.send_mpris_requests();
    }

    /// Sends the app what the script asked of the open tray menu.
    fn send_menu_request(&mut self) {
        if let Some(request) = self.port.take_menu_request() {
            let command = UiCommand::SystrayMenu(request);
            self.ctx.ui_sender().send_ui_command(command);
        }
    }

    /// Sends a notification request on its way: through the app when it must keep its order with
    /// an action, which only the app can ask a token for, else straight to the hub.
    fn send_notification_request(&self, request: NotificationRequest) {
        if request.keeps_order_with_invocations() {
            let command = UiCommand::Notifications(request);
            self.ctx.ui_sender().send_ui_command(command);
        } else {
            self.ctx.hub().request_notifications(request);
        }
    }

    /// Sends the app the media player controls the script queued, and tells the hub whether it
    /// wants the playback positions.
    fn send_mpris_requests(&mut self) {
        for control in self.port.take_mpris_controls() {
            self.ctx
                .ui_sender()
                .send_ui_command(UiCommand::Mpris(control));
        }
        if let Some(watching) = self.port.take_position_watch() {
            self.ctx.hub().watch_positions(self.ctx.id(), watching);
        }
    }

    /// Whether this module's surface has another size, on any monitor, than its last render
    /// used.
    pub(super) fn surface_size_changed(&self) -> bool {
        self.surface_sizes_used
            .iter()
            .any(|(monitor_id, used)| self.on_screen_size(monitor_id) != *used)
    }

    /// The size of this module's surface on `monitor_id`, as the hub has it.
    pub(super) fn on_screen_size(&self, monitor_id: &MonitorId) -> OnScreenSize {
        let hub = self.ctx.hub();
        let site = BarSite::new(self.ctx.bar().clone(), monitor_id.clone());
        let configured = hub.surface_sizes_rx().borrow().get(&site).copied();
        configured.map_or(OnScreenSize::Unknown, OnScreenSize::Pixels)
    }

    /// Whether the child sizes on the hub differ, on any monitor, from those its last render used.
    fn child_sizes_changed(&self) -> bool {
        let current_sizes = self.ctx.hub().module_sizes_rx().borrow().clone();
        self.render_pipeline
            .last_child_sizes()
            .iter()
            .any(|(mon_id, last_sizes)| last_sizes.as_ref() != current_sizes.get(mon_id))
    }
}

impl<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> EventLoop<F, LS, DS, US>
{
    pub(crate) async fn poll_next_event(
        &mut self,
        events_stream: &mut SelectAll<BoxStream<'static, SignalKind>>,
        watches: &mut Watches,
    ) -> EventLoopEvent {
        let ctx_id = self.ctx.id();
        let expiry = self.pointer_handler.sliders.holds().next_expiry();
        let (layout_rx, input_rx) = self.ctx.rxs_mut();

        tokio::select! {
            Some(sig) = events_stream.next(), if !events_stream.is_empty() => {
                drain_signals(sig, events_stream)
            }
            event = watches.next() => event,
            () = wait_until(expiry) => EventLoopEvent::SliderHoldExpired,
            res = layout_rx.changed() => watch_event(res, EventLoopEvent::LayoutChanged),
            res = input_rx.recv() => input_event(ctx_id, res),
        }
    }
}

/// Waits until `instant`, forever when there is none.
async fn wait_until(instant: Option<std::time::Instant>) {
    match instant {
        Some(instant) => tokio::time::sleep_until(instant.into()).await,
        None => std::future::pending().await,
    }
}

/// The signals that changed: `first`, and every other one `events_stream` already has ready.
fn drain_signals(
    first: SignalKind,
    events_stream: &mut SelectAll<BoxStream<'static, SignalKind>>,
) -> EventLoopEvent {
    let mut changed_signals = HashSet::new();
    changed_signals.insert(first);
    while let Some(Some(sig2)) = futures_util::FutureExt::now_or_never(events_stream.next()) {
        changed_signals.insert(sig2);
    }
    EventLoopEvent::Signals(changed_signals.into_iter().collect())
}

/// `event` when a watch reported a change, shutdown when its sender is gone.
fn watch_event(res: Result<(), RecvError>, event: EventLoopEvent) -> EventLoopEvent {
    res.map_or(EventLoopEvent::Shutdown, |()| event)
}

/// The event the next message of module `ctx_id`'s inbox yields: the interaction, or shutdown
/// once the router closed the inbox.
fn input_event(ctx_id: ModuleId, message: Option<InboxMessage>) -> EventLoopEvent {
    if let Some((monitor_id, event)) = message {
        return EventLoopEvent::Interaction(monitor_id, event);
    }
    log_input_closed(ctx_id);
    EventLoopEvent::Shutdown
}

/// Logs that the interaction channel of module `ctx_id` closed.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_input_closed(ctx_id: ModuleId) {
    tracing::debug!(module = %ctx_id, "ModuleActor input_rx closed");
}

#[cfg(test)]
mod tests {
    use super::{EventLoopEvent, input_event};
    use cranky_events::core::{InteractionEvent, PointerEvent, SurfaceKind};
    use cranky_primitives::geometry::Position;
    use cranky_primitives::{ModuleId, MonitorId};
    use cranky_test_utils::capture_logs;

    const MODULE: ModuleId = ModuleId::new(42);
    const TARGET: &str = "cranky_module_runtime::adapters::event_loop::runner";

    #[test]
    fn a_message_is_yielded_as_an_interaction_without_a_log() {
        let monitor = MonitorId::new("DP-1");
        let event = InteractionEvent::Pointer(PointerEvent::PointerMotion {
            surface: SurfaceKind::Bar,
            pos: Position::new(3, 4),
        });
        let message = (monitor.clone(), event.clone());
        let mut yielded = None;
        let logs = capture_logs(|| yielded = Some(input_event(MODULE, Some(message))));
        assert_eq!(yielded, Some(EventLoopEvent::Interaction(monitor, event)));
        assert_eq!(logs, "");
    }

    #[test]
    fn a_closed_inbox_is_logged_and_shuts_the_loop_down() {
        let mut yielded = None;
        let logs = capture_logs(|| yielded = Some(input_event(MODULE, None)));
        assert_eq!(yielded, Some(EventLoopEvent::Shutdown));
        let line = format!("DEBUG {TARGET}: ModuleActor input_rx closed module=42\n");
        assert_eq!(logs, line);
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl<
        F: CanvasFactory + 'static,
        LS: LayoutEventSender + 'static,
        DS: DisplayCommandSender + 'static,
        US: UiCommandSender + 'static,
    > EventLoop<F, LS, DS, US>
    {
        #[must_use]
        pub(crate) const fn render_pipeline(&self) -> &RenderPipeline {
            &self.render_pipeline
        }

        #[must_use]
        pub(crate) fn into_actor(self) -> crate::application::ModuleActor<F, LS, DS, US> {
            crate::application::ModuleActor::new(self.port, self.ctx, self.services)
        }
    }
}
