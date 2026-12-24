//! How the app carries out the display commands module actors send.

use super::fakes::RecordingDisplay;
use super::fixtures::{drain, errors_in, harness, hide_tooltip, send_all, show_tooltip};
use crate::app::test_fakes::FakeRegistry;
use cranky_config::domain::Config;
use cranky_events::core::SurfaceKind;
use cranky_primitives::cursor::CursorShape;
use cranky_primitives::{ModuleId, MonitorId};
use cranky_render::layout_engine::domain::{CursorRequest, DisplayCommand};
use cranky_test_utils::capture_logs;

/// Every command already queued behind the first one is carried out in the order it was sent,
/// and however many of them ask for a render, the display renders once, after all of them.
#[test]
fn test_handle_display_commands_drains_the_queue_and_renders_once_at_the_end() {
    cranky_test_utils::block_on(async {
        let mut harness = harness(Config::default(), FakeRegistry::default());
        let mut display = RecordingDisplay::new();
        let calls = display.calls();
        for command in [
            DisplayCommand::RequestRender,
            hide_tooltip(),
            DisplayCommand::RequestRender,
            show_tooltip(),
        ] {
            harness.queues.display.send(command).await.unwrap();
        }

        harness
            .app
            .handle_display_commands(show_tooltip(), &mut display);

        assert_eq!(
            drain(&calls),
            ["show Tooltip", "hide Tooltip", "show Tooltip", "render"]
        );
    });
}

/// Floating-surface requests alone do not render the bar.
#[test]
fn test_handle_display_commands_renders_only_when_asked() {
    cranky_test_utils::block_on(async {
        let mut harness = harness(Config::default(), FakeRegistry::default());
        let mut display = RecordingDisplay::new();
        let calls = display.calls();
        harness.queues.display.send(hide_tooltip()).await.unwrap();

        harness
            .app
            .handle_display_commands(show_tooltip(), &mut display);

        assert_eq!(drain(&calls), ["show Tooltip", "hide Tooltip"]);
    });
}

/// Each floating-surface request is logged when received and when it succeeds.
#[test]
fn test_handle_display_commands_logs_each_floating_request_it_carries_out() {
    let logs = capture_logs(|| {
        cranky_test_utils::block_on(async {
            let mut harness = harness(Config::default(), FakeRegistry::default());
            harness.queues.display.send(hide_tooltip()).await.unwrap();
            harness
                .app
                .handle_display_commands(show_tooltip(), &mut RecordingDisplay::new());
        });
    });

    assert_eq!(
        logs.lines().collect::<Vec<_>>(),
        [
            "DEBUG cranky::app::state: Received DisplayCommand::ShowFloatingSurface, calling display.show_floating_surface kind=Tooltip monitor_id=None anchor_rect=None offset=None parent=None",
            "DEBUG cranky::app::state: display.show_floating_surface succeeded",
            "DEBUG cranky::app::state: Received DisplayCommand::HideFloatingSurface, calling display.hide_floating_surface kind=Tooltip",
            "DEBUG cranky::app::state: display.hide_floating_surface succeeded",
        ]
    );
}

/// A floating-surface request the display refuses is logged as an error, and the commands
/// queued behind it are still carried out.
#[test]
fn test_handle_display_commands_logs_a_refused_request_and_goes_on() {
    let mut calls = Vec::new();
    let logs = capture_logs(|| {
        cranky_test_utils::block_on(async {
            let mut harness = harness(Config::default(), FakeRegistry::default());
            let mut display = RecordingDisplay::failing();
            let queued = [hide_tooltip(), DisplayCommand::RequestRender];
            send_all(&harness.queues.display, queued).await;
            harness
                .app
                .handle_display_commands(show_tooltip(), &mut display);
            calls = drain(&display.calls());
        });
    });

    assert_eq!(calls, ["show Tooltip", "hide Tooltip", "render"]);
    assert_eq!(
        errors_in(&logs),
        [
            "ERROR cranky::app::state: display.show_floating_surface failed err=Internal(\"no compositor\")",
            "ERROR cranky::app::state: display.hide_floating_surface failed err=Internal(\"no compositor\")",
        ]
    );
    assert!(!logs.contains("succeeded"));
}

/// A cursor request is handed to the display and does not render the bar.
#[test]
fn test_handle_display_commands_sets_the_cursor_without_rendering() {
    cranky_test_utils::block_on(async {
        let mut harness = harness(Config::default(), FakeRegistry::default());
        let mut display = RecordingDisplay::new();
        let calls = display.calls();
        let target = (ModuleId::new(1), MonitorId::new("DP-1"), SurfaceKind::Bar);
        let request = CursorRequest::new(target, CursorShape::Pointer);

        harness
            .app
            .handle_display_commands(DisplayCommand::SetCursor(request), &mut display);

        assert_eq!(drain(&calls), ["cursor Pointer"]);
    });
}
