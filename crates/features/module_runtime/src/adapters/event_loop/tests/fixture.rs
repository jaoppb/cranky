//! An event loop for module 42 wired to channels and recorders, for the tests that drive it and
//! read everything it sends.
use crate::adapters::event_loop::runner::EventLoop;
use crate::application::ModuleContext;
use crate::domain::RenderServices;
use crate::ports::{AnyModulePort, LayoutEvent, ModuleHandles, ModuleSenders};
use crate::test_support::{
    ChannelDisplaySender, ChannelLayoutSender, ChannelUiSender, MockCanvasFactory,
    RecordingSurfaceManager,
};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_primitives::geometry::Scale;
use cranky_primitives::{ChildBounds, LayoutSurface, ModuleId, MonitorId};
use cranky_render::layout_engine::domain::DisplayCommand;
use cranky_render::styling::adapters::fs_loader::CompositeStyleResolver;
use cranky_render::vdom::adapters::DefaultVdomDiffAdapter;
use cranky_render::vdom::domain::UiCommand;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use tokio::sync::watch;

/// The module every fixture event loop runs.
pub(in super::super) const MODULE: ModuleId = ModuleId::new(42);

/// The module that embeds a fixture module once `embed` placed it.
pub(in super::super) const PARENT: ModuleId = ModuleId::new(7);

/// An event loop whose senders all write to channels a test reads.
pub(in super::super) type ChannelEventLoop =
    EventLoop<MockCanvasFactory, ChannelLayoutSender, ChannelDisplaySender, ChannelUiSender>;

/// The receiving ends of everything a fixture event loop sends.
pub(in super::super) struct Sent {
    pub(in super::super) layout_events: Receiver<LayoutEvent>,
    pub(in super::super) display: Receiver<DisplayCommand>,
    pub(in super::super) ui_commands: Receiver<UiCommand>,
}

/// The ends of a fixture event loop a test feeds and reads.
pub(in super::super) struct Wiring {
    pub(in super::super) hub: Arc<SignalHub>,
    /// The bounds the parent gives the module, per monitor.
    pub(in super::super) layouts: watch::Sender<HashMap<MonitorId, ChildBounds>>,
    pub(in super::super) sent: Sent,
    pub(in super::super) surfaces: Arc<RecordingSurfaceManager>,
}

/// A hub on which Wayland reports DP-1 at `scale`.
pub(in super::super) fn hub_with_dp1(scale: f32) -> Arc<SignalHub> {
    let hub = Arc::new(SignalHub::new(Config::default()));
    hub.monitor_scales_tx()
        .send_replace(HashMap::from([(MonitorId::new("DP-1"), Scale::new(scale))]));
    hub
}

/// Senders that write to channels, with those channels' receiving ends.
fn channel_senders() -> (
    ModuleSenders<ChannelLayoutSender, ChannelDisplaySender, ChannelUiSender>,
    Sent,
) {
    let (layout_tx, layout_events) = channel();
    let (display_tx, display) = channel();
    let (ui_tx, ui_commands) = channel();
    let senders = ModuleSenders::new(
        Arc::new(ChannelLayoutSender::new(layout_tx)),
        Arc::new(ChannelDisplaySender::new(display_tx)),
        Arc::new(ChannelUiSender::new(ui_tx)),
    );
    let sent = Sent {
        layout_events,
        display,
        ui_commands,
    };
    (senders, sent)
}

/// The services of a module with no stylesheet, diffed by the default differ.
pub(in super::super) fn plain_services() -> RenderServices<MockCanvasFactory> {
    RenderServices::new(
        MockCanvasFactory,
        Arc::new(CompositeStyleResolver::new(vec![])),
        Arc::new(DefaultVdomDiffAdapter::new()),
    )
}

/// A top-level event loop for `MODULE` running `port` on `hub`, with every sender wired to a
/// channel and the surface manager recording each frame.
pub(in super::super) fn wired_event_loop(
    port: impl AnyModulePort + 'static,
    hub: Arc<SignalHub>,
) -> (ChannelEventLoop, Wiring) {
    let (senders, sent) = channel_senders();
    let (layouts, layout_rx) = watch::channel(HashMap::new());
    let surfaces = Arc::new(RecordingSurfaceManager::default());
    let handles = ModuleHandles::new(hub.clone(), surfaces.clone(), senders);
    let ctx = ModuleContext::new(MODULE, handles, layout_rx);
    let wiring = Wiring {
        hub,
        layouts,
        sent,
        surfaces,
    };
    (
        EventLoop::new(Box::new(port), ctx, plain_services()),
        wiring,
    )
}

/// `event_loop` embedded by `PARENT` on its `surface`.
pub(in super::super) fn embed(
    mut event_loop: ChannelEventLoop,
    surface: LayoutSurface,
) -> ChannelEventLoop {
    event_loop.ctx = event_loop
        .ctx
        .with_parent(Some(PARENT))
        .with_surface(surface);
    event_loop
}

/// `event_loop` of a bar that renders only on the outputs `patterns` accept.
pub(in super::super) fn on_outputs(
    mut event_loop: ChannelEventLoop,
    patterns: &[&str],
) -> ChannelEventLoop {
    let patterns = patterns
        .iter()
        .map(|pattern| (*pattern).to_string())
        .collect();
    event_loop.ctx = event_loop
        .ctx
        .with_monitors(cranky_config::domain::VariantOutputs::of_bar(
            cranky_config::domain::MonitorPatterns::new(patterns),
        ));
    event_loop
}

/// A hub on which Wayland reports no monitor.
pub(in super::super) fn empty_hub() -> Arc<SignalHub> {
    Arc::new(SignalHub::new(Config::default()))
}
