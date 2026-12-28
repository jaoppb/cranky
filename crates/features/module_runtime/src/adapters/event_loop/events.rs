//! What wakes a module's actor: the events its loop polls, and the watch channels some of them
//! come from.
use super::monitor_sizes::MonitorSizes;
use super::runner::watch_event;
use cranky_events::signals::{SignalKind, SurfaceSizesMap};
use cranky_primitives::MonitorId;
use std::collections::HashMap;

/// A request to render and answer: its number and the signals that were ready when it was read.
#[derive(Debug, PartialEq, Eq, Clone)]
pub(crate) struct RenderRequest {
    pub(super) number: u64,
    pub(super) signals: Vec<SignalKind>,
}

/// What one turn of the loop carries out.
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
    /// The app asked for a render and an answer.
    RenderRequested(RenderRequest),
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
    pub(super) async fn next(&mut self) -> EventLoopEvent {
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
