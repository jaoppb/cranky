//! What a module asks of the notifications that must stay in order: an action waits for its
//! activation token on a task of its own, so the app loop never does, and what was asked after
//! it waits behind it.
use std::sync::Arc;
use std::time::Duration;

use cranky_control::adapters::answered;
use cranky_control::domain::Reply;
use cranky_events::signals::SignalHub;
use cranky_events::state::notification_command::{
    ActionOrder, NotificationCommand, NotificationOrder,
};
use cranky_events::state::notifications::{ActivationToken, Invocation, NotificationRequest};
use cranky_wayland::ports::DisplayServerPort;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::CrankyApp;

/// How long an action waits for its token, from when the token was asked.
const TOKEN_WAIT: Duration = Duration::from_millis(200);

/// The answer to a token request, and until when it is waited for.
struct TokenWait {
    answer: oneshot::Receiver<ActivationToken>,
    until: Instant,
}

impl TokenWait {
    /// Asks `display` for a token now.
    fn ask(display: &mut impl DisplayServerPort) -> Self {
        let answer = display.request_activation_token();
        let now = Instant::now();
        let until = now.checked_add(TOKEN_WAIT).unwrap_or(now);
        Self { answer, until }
    }

    /// The token, when it comes in time.
    async fn token(self) -> Option<ActivationToken> {
        let token = tokio::time::timeout_at(self.until, self.answer).await;
        token.ok()?.ok()
    }
}

/// A request on its way to the hub.
enum Waiting {
    /// An action a module runs.
    Invocation(Invocation, TokenWait),
    /// An action the command line runs, and where its client is answered.
    Command(ActionOrder, TokenWait, oneshot::Sender<Reply>),
    /// A request that only keeps its place.
    Request(NotificationRequest),
}

impl Waiting {
    /// Hands this to `hub`, with the token when it came in time.
    async fn hand_over(self, hub: &Arc<SignalHub>) {
        match self {
            Self::Request(request) => hub.request_notifications(request),
            Self::Invocation(invocation, wait) => {
                let invocation = match wait.token().await {
                    Some(token) => invocation.with_token(token),
                    None => invocation,
                };
                hub.request_notifications(NotificationRequest::Invoke(invocation));
            }
            Self::Command(order, wait, reply) => {
                let order = match wait.token().await {
                    Some(token) => order.with_token(token),
                    None => order,
                };
                order_and_reply(hub, order, reply);
            }
        }
    }
}

/// Orders the action of the service and answers the client on a task of its own, so what was
/// asked next does not wait for the service.
fn order_and_reply(hub: &Arc<SignalHub>, order: ActionOrder, reply: oneshot::Sender<Reply>) {
    let (answer_tx, answer_rx) = oneshot::channel();
    let command = NotificationCommand::Invoke(order);
    hub.order_notifications(NotificationOrder::new(command, answer_tx));
    let hub = Arc::clone(hub);
    tokio::spawn(async move {
        let _ = reply.send(answered(&hub, answer_rx).await);
    });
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
            next.hand_over(&hub).await;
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
                Waiting::Invocation(invocation, TokenWait::ask(display))
            }
            other => Waiting::Request(other),
        };
        self.forwarder.send(waiting, self.deps.handles().hub());
    }

    /// Orders the action the command line asked for, with a token from `display`, in its place
    /// behind what the modules asked for; the sender of `asked` hears what the service answers.
    pub(super) fn order_in_turn(
        &mut self,
        asked: (ActionOrder, oneshot::Sender<Reply>),
        display: &mut impl DisplayServerPort,
    ) {
        let (order, reply) = asked;
        let waiting = Waiting::Command(order, TokenWait::ask(display), reply);
        self.forwarder.send(waiting, self.deps.handles().hub());
    }
}
