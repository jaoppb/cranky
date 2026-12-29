//! Answering the app's "render and answer" request: the module applies what it has ready, renders
//! every monitor it covers and then answers on the queue its size reports went through, so the app
//! has read those sizes by the time it reads the answer.
use super::runner::{EventLoop, EventLoopEvent, RenderRequest, ready_signals, watch_event};
use crate::application::LayoutWatch;
use crate::ports::{LayoutEvent, LayoutEventSender};
use cranky_canvas::ports::canvas::CanvasFactory;
use cranky_events::signals::SignalKind;
use cranky_primitives::MonitorId;
use cranky_render::layout_engine::domain::DisplayCommandSender;
use cranky_render::layout_engine::ports::LayoutEnginePort;
use cranky_render::vdom::domain::UiCommandSender;
use futures_util::stream::{BoxStream, SelectAll};
use std::collections::HashMap;
use tokio::sync::watch;

/// What the app sent a module through its own channels.
pub(super) enum FromApp {
    /// New bounds, or the end of the channel they came through.
    Bounds(EventLoopEvent),
    /// A request to render and answer, by its number.
    Request(u64),
}

impl FromApp {
    /// The event this is, a request taking with it the signals `events_stream` has ready.
    pub(super) fn into_event(
        self,
        events_stream: &mut SelectAll<BoxStream<'static, SignalKind>>,
    ) -> EventLoopEvent {
        match self {
            Self::Bounds(event) => event,
            Self::Request(number) => {
                let signals = ready_signals(events_stream).into_iter().collect();
                EventLoopEvent::RenderRequested(RenderRequest { number, signals })
            }
        }
    }
}

/// Waits for new bounds or a request.
pub(super) async fn next_from_app(
    layouts: &mut LayoutWatch,
    requests: &mut Option<watch::Receiver<u64>>,
) -> FromApp {
    tokio::select! {
        res = layouts.changed() => {
            FromApp::Bounds(watch_event(res, EventLoopEvent::LayoutChanged))
        }
        number = next_request(requests) => FromApp::Request(number),
    }
}

/// The number of the newest request, waiting for one; never resolves with no channel, and drops a
/// channel whose sender is gone.
async fn next_request(requests: &mut Option<watch::Receiver<u64>>) -> u64 {
    if let Some(receiver) = requests
        && receiver.changed().await.is_ok()
    {
        return *receiver.borrow_and_update();
    }
    *requests = None;
    std::future::pending().await
}

impl<
    F: CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
> EventLoop<F, LS, DS, US>
{
    /// Refreshes the script for what is ready, renders every monitor and answers `request`.
    pub(super) fn answer<E: LayoutEnginePort + Default>(
        &mut self,
        layout_engines: &mut HashMap<MonitorId, E>,
        (request, subs): (&RenderRequest, &[SignalKind]),
    ) {
        if !self.refresh_for(&request.signals) && self.take_layout_change() {
            self.refresh_port(subs);
        }
        let _ = self.follow_monitor_sizes();
        self.render_all_monitors(layout_engines);
        let answer = LayoutEvent::Rendered {
            module_id: self.ctx.id(),
            number: request.number,
        };
        self.ctx.layout_sender().send_layout_event(answer);
    }

    /// Whether new bounds are waiting to be read, which this marks as read.
    fn take_layout_change(&mut self) -> bool {
        let layouts = self.ctx.rxs_mut().0;
        let changed = layouts.has_changed().unwrap_or(false);
        layouts.mark_unchanged();
        changed
    }
}
