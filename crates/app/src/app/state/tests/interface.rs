//! How the app carries out the UI commands module actors send.

use super::fakes::RecordingSni;
use super::fixtures::{drain, errors_in, harness, send_all, systray_action};
use crate::app::test_fakes::FakeRegistry;
use cranky_config::domain::Config;
use cranky_events::state::notifications::NotificationRequest;
use cranky_render::vdom::domain::UiCommand;
use cranky_test_utils::capture_logs;
use std::time::Duration;

/// Waits, for at most five seconds, until `marker` holds `ran`.
async fn wait_for_ran(marker: &std::path::Path) {
    for _ in 0..250 {
        if std::fs::read_to_string(marker).is_ok_and(|text| text == "ran") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// An `Exec` command runs its text through `sh -c`, and is logged first.
#[test]
fn test_handle_ui_commands_runs_exec_through_the_shell() {
    let marker =
        std::env::temp_dir().join(format!("cranky-test-state-exec-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let command = format!("printf ran > '{}'", marker.display());
    let logs = capture_logs(|| {
        cranky_test_utils::block_on(async {
            let mut harness = harness(Config::default(), FakeRegistry::default());
            harness
                .app
                .handle_ui_commands(UiCommand::Exec(command.clone()), &RecordingSni::new())
                .await;
            wait_for_ran(&marker).await;
        });
    });

    let ran = std::fs::read_to_string(&marker);
    let _ = std::fs::remove_file(&marker);
    assert_eq!(ran.unwrap(), "ran");
    assert!(logs.contains(&format!(
        "DEBUG cranky::app::state: Executing shell command: {command}"
    )));
}

/// Every command already queued behind the first one is carried out, in the order it was sent.
#[test]
fn test_handle_ui_commands_drains_the_queue_in_order() {
    cranky_test_utils::block_on(async {
        let mut harness = harness(Config::default(), FakeRegistry::default());
        let sni = RecordingSni::new();
        let queued = [
            systray_action("nm", "Activate"),
            systray_action("vol", "ContextMenu"),
        ];
        send_all(&harness.queues.interface, queued).await;

        harness
            .app
            .handle_ui_commands(systray_action("bt", "SecondaryActivate"), &sni)
            .await;

        assert_eq!(
            drain(&sni.calls()),
            [
                "bt SystrayActionCall { name: SecondaryActivate, position: None, monitor: Some(MonitorId(\"DP-1\")) }",
                "nm SystrayActionCall { name: Activate, position: None, monitor: Some(MonitorId(\"DP-1\")) }",
                "vol SystrayActionCall { name: ContextMenu, position: None, monitor: Some(MonitorId(\"DP-1\")) }",
            ]
        );
    });
}

/// A request for the open tray menu goes to the tray host.
#[test]
fn test_handle_ui_commands_hands_a_menu_request_to_the_tray() {
    cranky_test_utils::block_on(async {
        let mut harness = harness(Config::default(), FakeRegistry::default());
        let sni = RecordingSni::new();
        let close = UiCommand::SystrayMenu(cranky_events::state::systray::MenuRequest::Close);

        harness.app.handle_ui_commands(close, &sni).await;

        assert_eq!(drain(&sni.calls()), ["menu Close"]);
    });
}

/// A click that asked something of the notifications reaches the channel their service borrows.
#[test]
fn test_handle_ui_commands_hands_a_notification_request_to_the_hub() {
    cranky_test_utils::block_on(async {
        let mut harness = harness(Config::default(), FakeRegistry::default());
        let mut loan = harness.app.hub().notification_requests().borrow().await;

        harness
            .app
            .handle_ui_commands(
                UiCommand::Notifications(NotificationRequest::ToggleDnd),
                &RecordingSni::new(),
            )
            .await;

        let received = tokio::time::timeout(Duration::from_secs(5), loan.recv()).await;
        drop(loan);
        assert_eq!(received, Ok(Some(NotificationRequest::ToggleDnd)));
    });
}

/// A systray action is logged when received and when it succeeds.
#[test]
fn test_handle_ui_commands_logs_a_systray_action_and_its_success() {
    let logs = capture_logs(|| {
        cranky_test_utils::block_on(async {
            let mut harness = harness(Config::default(), FakeRegistry::default());
            harness
                .app
                .handle_ui_commands(systray_action("nm", "Activate"), &RecordingSni::new())
                .await;
        });
    });

    assert_eq!(
        logs.lines().collect::<Vec<_>>(),
        [
            "DEBUG cranky::app::state: Received UiCommand::SystrayAction, triggering SNI action id=SystrayId(\"nm\") action=Activate pos=None",
            "DEBUG cranky::app::state: SNI trigger_action succeeded id=SystrayId(\"nm\") action=Activate",
        ]
    );
}

/// A systray action the host refuses is logged as an error, and the commands queued behind it
/// are still carried out.
#[test]
fn test_handle_ui_commands_logs_a_refused_systray_action_and_goes_on() {
    let mut calls = Vec::new();
    let logs = capture_logs(|| {
        cranky_test_utils::block_on(async {
            let mut harness = harness(Config::default(), FakeRegistry::default());
            let sni = RecordingSni::failing();
            let queued = [systray_action("vol", "ContextMenu")];
            send_all(&harness.queues.interface, queued).await;
            harness
                .app
                .handle_ui_commands(systray_action("nm", "Activate"), &sni)
                .await;
            calls = drain(&sni.calls());
        });
    });

    assert_eq!(calls.len(), 2);
    assert_eq!(
        errors_in(&logs),
        [
            "ERROR cranky::app::state: SNI trigger_action failed id=SystrayId(\"nm\") action=Activate err=ActionFailed { id: \"nm\", error: \"item gone\" }",
            "ERROR cranky::app::state: SNI trigger_action failed id=SystrayId(\"vol\") action=ContextMenu err=ActionFailed { id: \"vol\", error: \"item gone\" }",
        ]
    );
    assert!(!logs.contains("succeeded"));
}
