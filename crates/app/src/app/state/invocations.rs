//! What a module asks of the notifications that must stay in order: an action waits for its
//! activation token on a task of its own, so the app loop never does, and what was asked after
//! it waits behind it.
use std::sync::Arc;
use std::time::Duration;

use cranky_events::signals::SignalHub;
use cranky_events::state::notifications::{ActivationToken, Invocation, NotificationRequest};
use cranky_wayland::ports::DisplayServerPort;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::CrankyApp;

/// How long an action waits for its token, from when the token was asked.
const TOKEN_WAIT: Duration = Duration::from_millis(200);

/// A request on its way to the hub.
enum Waiting {
    /// An action, the answer to its token request, and until when that is waited for.
    Invocation(Invocation, oneshot::Receiver<ActivationToken>, Instant),
    /// A request that only keeps its place.
    Request(NotificationRequest),
}

impl Waiting {
    /// The request, with the token when it came in time.
    async fn ready(self) -> NotificationRequest {
        match self {
            Self::Request(request) => request,
            Self::Invocation(invocation, answer, until) => {
                let token = tokio::time::timeout_at(until, answer).await;
                NotificationRequest::Invoke(match token {
                    Ok(Ok(token)) => invocation.with_token(token),
                    _ => invocation,
                })
            }
        }
    }
}

/// The queue to the task that hands requests to the hub in order, started on first use.
#[derive(Debug, Default)]
pub(super) struct Forwarder {
    queue: Option<mpsc::UnboundedSender<Waiting>>,
}

impl Forwarder {
    fn send(&mut self, waiting: Waiting, hub: &Arc<SignalHub>) {
        let queue = self.queue.get_or_insert_with(|| start(Arc::clone(hub)));
        // The task ends only when this queue is dropped.
        let _ = queue.send(waiting);
    }
}

fn start(hub: Arc<SignalHub>) -> mpsc::UnboundedSender<Waiting> {
    let (queue, mut waiting) = mpsc::unbounded_channel::<Waiting>();
    tokio::spawn(async move {
        while let Some(next) = waiting.recv().await {
            hub.request_notifications(next.ready().await);
        }
    });
    queue
}

impl<
    R: cranky_module_runtime::ports::ModuleRegistryPort<F, LS, DS, US, Snd> + 'static,
    F: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
    Snd: cranky_module_runtime::ports::LayoutSender + 'static,
> CrankyApp<R, F, LS, DS, US, Snd>
{
    /// Hands `request` to the notification service behind those made before it, asking `display`
    /// for a token first when it runs an action.
    pub(super) fn send_in_order(
        &mut self,
        request: NotificationRequest,
        display: &mut impl DisplayServerPort,
    ) {
        let waiting = match request {
            NotificationRequest::Invoke(invocation) => {
                let answer = display.request_activation_token();
                let now = Instant::now();
                let until = now.checked_add(TOKEN_WAIT).unwrap_or(now);
                Waiting::Invocation(invocation, answer, until)
            }
            other => Waiting::Request(other),
        };
        self.forwarder.send(waiting, self.deps.handles().hub());
    }
}
