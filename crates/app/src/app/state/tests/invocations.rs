//! How the app sends what modules ask of the notifications while an action waits for its token.

use std::time::{Duration, Instant};

use super::fakes::{RecordingDisplay, RecordingSni, Tokens};
use super::fixtures::{TestApp, app_over, drain};
use crate::app::test_fakes::FakeRegistry;
use cranky_config::domain::Config;
use cranky_events::signals::RequestLoan;
use cranky_events::state::notifications::{ActivationToken, Invocation, NotificationRequest};
use cranky_render::vdom::domain::UiCommand;
use cranky_test_utils::block_on;

async fn ask(app: &mut TestApp, request: NotificationRequest, display: &mut RecordingDisplay) {
    let command = UiCommand::Notifications(request);
    let deferred = app.handle_ui_commands(command, &RecordingSni::new()).await;
    app.run_display_commands(deferred, display);
}

fn invoke(id: u32) -> NotificationRequest {
    NotificationRequest::Invoke(Invocation::new(id, "reply".into()))
}

fn with_token(id: u32) -> NotificationRequest {
    let invocation = Invocation::new(id, "reply".into());
    NotificationRequest::Invoke(invocation.with_token(ActivationToken::new("t0".into())))
}

async fn next(loan: &mut RequestLoan<NotificationRequest>) -> NotificationRequest {
    let received = tokio::time::timeout(Duration::from_secs(5), loan.recv()).await;
    received.unwrap().unwrap()
}

/// An app and the notification requests that reach its hub.
async fn listening() -> (TestApp, RequestLoan<NotificationRequest>) {
    let (app, hub) = app_over(Config::default(), FakeRegistry::default());
    let loan = hub.notification_requests().borrow().await;
    (app, loan)
}

#[test]
fn test_an_action_reaches_the_hub_with_the_token_of_the_display() {
    block_on(async {
        let (mut app, mut loan) = listening().await;
        let mut display = RecordingDisplay::with_tokens(Tokens::Issued("t0"));

        ask(&mut app, invoke(7), &mut display).await;

        assert_eq!(next(&mut loan).await, with_token(7));
    });
}

#[test]
fn test_an_unanswered_token_holds_nothing_else_up() {
    block_on(async {
        let (mut app, mut loan) = listening().await;
        let mut display = RecordingDisplay::with_tokens(Tokens::Silent(Vec::new()));
        let asked = Instant::now();

        ask(&mut app, invoke(7), &mut display).await;
        ask(&mut app, NotificationRequest::ToggleDnd, &mut display).await;

        assert_eq!(next(&mut loan).await, NotificationRequest::ToggleDnd);
        assert!(asked.elapsed() < Duration::from_millis(150));
        assert_eq!(next(&mut loan).await, invoke(7));
        assert!(asked.elapsed() >= Duration::from_millis(200));
    });
}

/// What is asked behind an action still waiting for its token.
async fn behind_a_waiting_action(app: &mut TestApp, answering: &mut RecordingDisplay) {
    ask(app, invoke(8), answering).await;
    ask(app, NotificationRequest::Dismiss(8), answering).await;
    ask(app, NotificationRequest::Clear, answering).await;
}

#[test]
fn test_actions_dismissals_and_clears_keep_their_order() {
    block_on(async {
        let (mut app, mut loan) = listening().await;
        let mut silent = RecordingDisplay::with_tokens(Tokens::Silent(Vec::new()));
        let mut answering = RecordingDisplay::with_tokens(Tokens::Issued("t0"));

        ask(&mut app, invoke(7), &mut silent).await;
        behind_a_waiting_action(&mut app, &mut answering).await;

        assert_eq!(next(&mut loan).await, invoke(7));
        assert_eq!(next(&mut loan).await, with_token(8));
        assert_eq!(next(&mut loan).await, NotificationRequest::Dismiss(8));
        assert_eq!(next(&mut loan).await, NotificationRequest::Clear);
    });
}

#[test]
fn test_a_dismissal_with_nothing_waiting_asks_for_no_token() {
    block_on(async {
        let (mut app, mut loan) = listening().await;
        let mut display = RecordingDisplay::new();
        let calls = display.calls();
        let asked = Instant::now();

        ask(&mut app, NotificationRequest::Dismiss(3), &mut display).await;

        assert_eq!(next(&mut loan).await, NotificationRequest::Dismiss(3));
        assert!(asked.elapsed() < Duration::from_millis(150));
        assert_eq!(drain(&calls), Vec::<String>::new());
    });
}
