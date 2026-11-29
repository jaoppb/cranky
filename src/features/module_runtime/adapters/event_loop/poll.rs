use super::events::EventLoopEvent;
use super::runner::EventLoop;
use crate::features::layout_engine::domain::DisplayCommandSender;
use crate::features::module_runtime::ports::LayoutEventSender;
use crate::features::vdom::domain::UiCommandSender;
use crate::shared::events::core::PointerMessage;
use crate::shared::events::signals::SignalKind;
use crate::shared::primitives::ModuleId;
use crate::shared::primitives::MonitorId;
use crate::shared::rendering::ports::canvas::CanvasFactory;
use futures_util::StreamExt;
use futures_util::stream::{BoxStream, SelectAll};
use std::collections::{HashMap, HashSet};
use tokio::sync::watch::error::RecvError;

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
        module_sizes_rx: &mut tokio::sync::watch::Receiver<
            HashMap<MonitorId, crate::shared::primitives::ChildSizesMap>,
        >,
    ) -> EventLoopEvent {
        let ctx_id = self.ctx.id();
        let (layout_rx, input_rx) = self.ctx.rxs_mut();

        tokio::select! {
            Some(sig) = events_stream.next(), if !events_stream.is_empty() => {
                drain_signals(sig, events_stream)
            }
            res = module_sizes_rx.changed() => watch_event(res, EventLoopEvent::ModuleSizesChanged),
            res = layout_rx.changed() => watch_event(res, EventLoopEvent::LayoutChanged),
            res = input_rx.recv() => input_event(ctx_id, res),
        }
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
fn input_event(ctx_id: ModuleId, message: Option<PointerMessage>) -> EventLoopEvent {
    if let Some((_, monitor_id, event)) = message {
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
    use crate::features::module_runtime::test_support::capture_logs;
    use crate::shared::events::core::{InteractionEvent, PointerEvent, SurfaceKind};
    use crate::shared::primitives::geometry::Position;
    use crate::shared::primitives::{ModuleId, MonitorId};

    const MODULE: ModuleId = ModuleId::new(42);
    const TARGET: &str = "cranky::features::module_runtime::adapters::event_loop::poll";

    #[test]
    fn a_message_is_yielded_as_an_interaction_without_a_log() {
        let monitor = MonitorId::new("DP-1");
        let event = InteractionEvent::Pointer(PointerEvent::PointerMotion {
            surface: SurfaceKind::Bar,
            pos: Position::new(3, 4),
        });
        let message = (MODULE, monitor.clone(), event.clone());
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
