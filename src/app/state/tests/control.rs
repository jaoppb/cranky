//! How the app answers and carries out the commands clients send over the control socket.

use super::fakes::RecordingDisplay;
use super::fixtures::{drain, harness};
use super::reload::bar_and_clock;
use crate::app::state::run_loop::{Queued, SignalReceivers, Wakeup};
use crate::features::control::domain::{ControlCommand, ControlRequest, Reply};
use crate::shared::config::domain::Config;
use tokio::sync::{mpsc, oneshot};

/// What the app did with a command: its answer, the registry calls it made, and the display
/// calls.
struct Outcome {
    reply: Reply,
    reloads: Vec<String>,
    display: Vec<String>,
}

/// Sends `command` to an app over the registry of a `bar` and a `clock`, and reports what it did.
fn handle(command: ControlCommand) -> Outcome {
    crate::test_utils::block_on(async {
        let registry = bar_and_clock();
        let calls = registry.calls.clone();
        let mut app = harness(Config::default(), registry).app;
        drain(&calls);
        let mut display = RecordingDisplay::new();
        let (reply_tx, mut reply_rx) = oneshot::channel();

        app.handle_control_request(ControlRequest::new(command, reply_tx), &mut display);

        let mut reloads = drain(&calls);
        reloads.sort();
        Outcome {
            reply: reply_rx.try_recv().unwrap(),
            reloads,
            display: drain(&display.calls()),
        }
    })
}

fn module(name: &str) -> ControlCommand {
    ControlCommand::ModuleReload(Some(name.to_string()))
}

fn style(name: &str) -> ControlCommand {
    ControlCommand::StyleReload(Some(name.to_string()))
}

#[test]
fn test_reloading_a_named_module_reloads_it_and_renders() {
    let outcome = handle(module("clock"));

    assert_eq!(outcome.reply, Ok(()));
    assert_eq!(outcome.reloads, ["reload clock"]);
    assert_eq!(outcome.display, ["render"]);
}

#[test]
fn test_reloading_without_a_name_reloads_every_module() {
    let outcome = handle(ControlCommand::ModuleReload(None));

    assert_eq!(outcome.reply, Ok(()));
    assert_eq!(outcome.reloads, ["reload bar", "reload clock"]);
    assert_eq!(outcome.display, ["render"]);
}

#[test]
fn test_an_unknown_module_is_refused_and_nothing_reloads() {
    let outcome = handle(module("weather"));

    assert_eq!(outcome.reply.unwrap_err().code(), "unknown_module");
    assert_eq!(outcome.reloads, Vec::<String>::new());
    assert_eq!(outcome.display, Vec::<String>::new());
}

#[test]
fn test_reloading_the_base_style_or_no_style_reloads_every_module() {
    for command in [style("base"), ControlCommand::StyleReload(None)] {
        let outcome = handle(command.clone());

        assert_eq!(outcome.reply, Ok(()), "{command:?}");
        assert_eq!(
            outcome.reloads,
            ["reload bar", "reload clock"],
            "{command:?}"
        );
    }
}

#[test]
fn test_reloading_a_style_reloads_the_modules_that_use_it() {
    let outcome = handle(style("clock-theme"));

    assert_eq!(outcome.reply, Ok(()));
    assert_eq!(outcome.reloads, ["reload clock"]);
    assert_eq!(outcome.display, ["render"]);
}

#[test]
fn test_a_style_no_loaded_module_uses_is_refused() {
    for name in ["no-such-sheet", "shared", "../etc/passwd", ""] {
        let outcome = handle(style(name));

        assert_eq!(
            outcome.reply.unwrap_err().code(),
            "unknown_style",
            "{name:?}"
        );
        assert!(outcome.reloads.is_empty(), "{name:?}");
    }
}

/// A request on the control channel wakes the run loop, which hands it to its handler.
#[test]
fn test_a_control_request_wakes_the_run_loop() {
    crate::test_utils::block_on(async {
        let mut harness = harness(Config::default(), bar_and_clock());
        let (requests_tx, requests_rx) = mpsc::channel(4);
        harness.app.set_control_requests(requests_rx);
        let (reply_tx, _reply_rx) = oneshot::channel();
        requests_tx
            .send(ControlRequest::new(module("clock"), reply_tx))
            .await
            .unwrap();
        let mut signals = SignalReceivers::new(&harness.hub);
        let mut display = RecordingDisplay::new();

        let wakeup = harness.app.next_wakeup(&mut display, &mut signals).await;

        let Wakeup::Queued(Queued::Control(request)) = wakeup else {
            panic!("expected a control request");
        };
        let (command, _reply) = request.into_parts();
        assert_eq!(command, module("clock"));
    });
}
