//! A display server and a systray host that write down what the app asks of them.

use async_trait::async_trait;
use cranky_events::signals::BarSite;
use cranky_events::state::notifications::ActivationToken;
use cranky_events::state::systray::{MenuRequest, SystrayActionCall, SystrayId};
use cranky_module_runtime::ports::LayoutSender;
use cranky_primitives::ModuleId;
use cranky_render::layout_engine::domain::{CursorRequest, FloatingKind, ShowFloating};
use cranky_systray::ports::{SniPort, SniPortError};
use cranky_wayland::ports::{AppReadModel, DisplayServerError, DisplayServerPort, SurfaceWait};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

/// How long `RecordingDisplay::wait_for_events` waits before it ends `run`: long enough for the
/// loop to drain whatever a test queued, since every queued wakeup is ready at once.
const IDLE: Duration = Duration::from_millis(200);

/// Whether a fake grants what it is asked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Grants,
    Refuses,
}

/// What a `RecordingDisplay` was asked, in order.
pub(super) type CallLog = Arc<Mutex<Vec<String>>>;

/// What a `RecordingDisplay` does with a request for an activation token.
#[derive(Default)]
pub(super) enum Tokens {
    /// The compositor offers none.
    #[default]
    Missing,
    /// Answers each request with this token.
    Issued(&'static str),
    /// Never answers; the requests are kept here so their receivers stay open.
    Silent(Vec<oneshot::Sender<ActivationToken>>),
}

/// A display server that writes down every floating-surface request, flush, dispatch and render it
/// gets, in order. Its `wait_for_events` fails once the loop has been idle for `IDLE`, which
/// ends `CrankyApp::run`; built `failing`, its floating-surface requests and its dispatch fail,
/// and its `wait_for_events` wakes at once so that the dispatch is reached.
pub(super) struct RecordingDisplay {
    calls: CallLog,
    answer: Answer,
    tokens: Tokens,
    waits: Vec<SurfaceWait>,
}

impl RecordingDisplay {
    /// A display server that treats token requests as `tokens` says.
    pub(super) fn with_tokens(tokens: Tokens) -> Self {
        Self {
            tokens,
            ..Self::new()
        }
    }

    /// A display server whose every request succeeds.
    pub(super) fn new() -> Self {
        Self {
            calls: Arc::default(),
            answer: Answer::Grants,
            tokens: Tokens::Missing,
            waits: Vec::new(),
        }
    }

    /// A display server whose floating-surface requests and dispatch fail.
    pub(super) fn failing() -> Self {
        Self {
            calls: Arc::default(),
            answer: Answer::Refuses,
            tokens: Tokens::Missing,
            waits: Vec::new(),
        }
    }

    /// A handle on the requests this server records.
    pub(super) fn calls(&self) -> CallLog {
        self.calls.clone()
    }

    /// Reports the surfaces of `waits` as waiting to resize, until they are released.
    pub(super) fn report_waiting(&mut self, waits: Vec<SurfaceWait>) {
        self.waits = waits;
    }

    fn record(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    fn outcome(&self) -> Result<(), DisplayServerError> {
        if self.answer == Answer::Refuses {
            Err(DisplayServerError::Internal("no compositor".to_string()))
        } else {
            Ok(())
        }
    }
}

#[async_trait]
impl DisplayServerPort for RecordingDisplay {
    async fn wait_for_events(&mut self) -> Result<(), DisplayServerError> {
        if self.answer == Answer::Refuses {
            return Ok(());
        }
        tokio::time::sleep(IDLE).await;
        Err(DisplayServerError::Internal("idle".to_string()))
    }

    fn dispatch_pending(&mut self) -> Result<(), DisplayServerError> {
        self.record("dispatch".to_string());
        self.outcome()
    }

    fn flush(&mut self) -> Result<(), DisplayServerError> {
        self.record("flush".to_string());
        Ok(())
    }

    fn render_all<Snd: LayoutSender + 'static>(
        &mut self,
        _read_model: &AppReadModel,
        _layout_senders: &HashMap<ModuleId, Snd>,
    ) -> Result<(), DisplayServerError> {
        self.record("render".to_string());
        Ok(())
    }

    fn waiting_surfaces(&self) -> Vec<SurfaceWait> {
        self.waits.clone()
    }

    fn release_surfaces(&mut self, sites: &[BarSite]) -> Result<(), DisplayServerError> {
        let released = sites
            .iter()
            .map(|site| site.bar().as_str())
            .collect::<Vec<_>>();
        self.record(format!("release {}", released.join(" ")));
        self.waits.retain(|wait| !sites.contains(wait.site()));
        self.outcome()
    }

    fn show_floating_surface(&mut self, floating: ShowFloating) -> Result<(), DisplayServerError> {
        self.record(format!("show {:?}", floating.kind()));
        self.outcome()
    }

    fn hide_floating_surface(&mut self, kind: &FloatingKind) -> Result<(), DisplayServerError> {
        self.record(format!("hide {kind:?}"));
        self.outcome()
    }

    fn request_activation_token(&mut self) -> oneshot::Receiver<ActivationToken> {
        self.record("token".to_string());
        let (answer, answered) = oneshot::channel();
        match &mut self.tokens {
            Tokens::Missing => {}
            Tokens::Issued(token) => {
                let _ = answer.send(ActivationToken::new((*token).to_string()));
            }
            Tokens::Silent(kept) => kept.push(answer),
        }
        answered
    }

    fn set_cursor(&mut self, request: &CursorRequest) -> Result<(), DisplayServerError> {
        self.record(format!("cursor {:?}", request.shape()));
        self.outcome()
    }
}

/// A systray host that writes down every action it is asked to trigger, as
/// `<item id> <action call>`, and fails each one when built `failing`.
pub(super) struct RecordingSni {
    calls: CallLog,
    answer: Answer,
}

impl RecordingSni {
    /// A host whose every action succeeds.
    pub(super) fn new() -> Self {
        Self {
            calls: Arc::default(),
            answer: Answer::Grants,
        }
    }

    /// A host whose every action fails.
    pub(super) fn failing() -> Self {
        Self {
            calls: Arc::default(),
            answer: Answer::Refuses,
        }
    }

    /// A handle on the actions this host records.
    pub(super) fn calls(&self) -> CallLog {
        self.calls.clone()
    }
}

#[async_trait]
impl SniPort for RecordingSni {
    async fn start(&mut self) -> Result<(), SniPortError> {
        Ok(())
    }

    async fn menu_request(&self, request: MenuRequest) {
        self.calls.lock().unwrap().push(format!("menu {request:?}"));
    }

    async fn trigger_action(
        &self,
        id: &SystrayId,
        call: &SystrayActionCall,
    ) -> Result<(), SniPortError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{} {call:?}", id.as_str()));
        if self.answer == Answer::Refuses {
            return Err(SniPortError::ActionFailed {
                id: id.as_str().to_string(),
                error: "item gone".to_string(),
            });
        }
        Ok(())
    }
}
