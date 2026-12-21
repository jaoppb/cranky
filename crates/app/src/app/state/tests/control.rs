//! How the app answers and carries out the commands clients send over the control socket.

use super::fakes::RecordingDisplay;
use super::fixtures::{drain, harness};
use super::reload::bar_and_clock;
use crate::app::state::run_loop::{Queued, SignalReceivers, Wakeup};
use cranky_config::domain::Config;
use cranky_control::domain::{ControlCommand, ControlRequest, Reply};
use cranky_control::instances::{Answer, ModuleInstance, ModuleRole};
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
    cranky_test_utils::block_on(async {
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

    assert_eq!(outcome.reply, Ok(Answer::Done));
    assert_eq!(outcome.reloads, ["reload clock"]);
    assert_eq!(outcome.display, ["render"]);
}

#[test]
fn test_reloading_without_a_name_reloads_every_module() {
    let outcome = handle(ControlCommand::ModuleReload(None));

    assert_eq!(outcome.reply, Ok(Answer::Done));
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

        assert_eq!(outcome.reply, Ok(Answer::Done), "{command:?}");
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

    assert_eq!(outcome.reply, Ok(Answer::Done));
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
    cranky_test_utils::block_on(async {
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

/// A registry of two bars, `main` (root 0, clock 1) and `side` (root 2, clock 3).
fn registry_of_two_bars() -> crate::app::test_fakes::FakeRegistry {
    use crate::app::test_fakes::plain_variant;
    use cranky_primitives::{BarName, ModuleId, ModuleKey, ModuleName};
    use std::collections::{BTreeMap, HashMap};
    let mut registry = bar_and_clock();
    let main = BarName::main();
    let side = BarName::new("side").unwrap();
    let key = |bar: &BarName, name: &str| ModuleKey::from_name(bar.clone(), name);
    registry
        .module_names
        .insert(ModuleId::new(2), ModuleName::new("bar"));
    registry
        .module_names
        .insert(ModuleId::new(3), ModuleName::new("clock"));
    registry.module_keys = HashMap::from([
        (ModuleId::new(0), key(&main, "bar")),
        (ModuleId::new(1), key(&main, "clock")),
        (ModuleId::new(2), key(&side, "bar")),
        (ModuleId::new(3), key(&side, "clock")),
    ]);
    registry.root_modules = BTreeMap::from([
        (plain_variant(main), ModuleId::new(0)),
        (plain_variant(side), ModuleId::new(2)),
    ]);
    registry
}

/// The instances an app answers `module.instances` with, over [`registry_of_two_bars`] where
/// `main` renders on `DP-1` and `HDMI-A-1`, and `side` on `DP-1` only.
fn instances_of_two_bars() -> Vec<ModuleInstance> {
    use cranky_primitives::{ModuleId, MonitorId, Size};
    cranky_test_utils::block_on(async {
        let mut app = harness(Config::default(), registry_of_two_bars()).app;
        let extent = Size::new(10, 10);
        let sized = |ids: &[u32]| ids.iter().map(|id| (ModuleId::new(*id), extent)).collect();
        let per_monitor = app.read_model.module_sizes_mut();
        per_monitor.insert(MonitorId::new("HDMI-A-1"), sized(&[0, 1]));
        per_monitor.insert(MonitorId::new("DP-1"), sized(&[0, 1, 2, 3]));
        let mut display = RecordingDisplay::new();
        let (reply_tx, mut reply_rx) = oneshot::channel();
        let query = ControlRequest::new(ControlCommand::ModuleInstances, reply_tx);

        app.handle_control_request(query, &mut display);

        assert!(
            display.calls().lock().unwrap().is_empty(),
            "a query never renders"
        );
        let Ok(Answer::Instances(instances)) = reply_rx.try_recv().unwrap() else {
            panic!("expected instances");
        };
        instances
    })
}

#[test]
fn test_instances_are_named_by_bar_and_listed_in_order() {
    let names: Vec<String> = instances_of_two_bars()
        .iter()
        .map(ModuleInstance::name)
        .collect();

    assert_eq!(names, ["main/bar", "main/clock", "side/bar", "side/clock"]);
}

#[test]
fn test_an_instance_lists_the_outputs_it_renders_on_and_whether_it_is_the_root() {
    let instances = instances_of_two_bars();
    let summary: Vec<(&str, Vec<&str>, ModuleRole)> = instances
        .iter()
        .map(|instance| {
            let outputs = instance.outputs().iter().map(String::as_str).collect();
            (instance.module(), outputs, instance.role())
        })
        .collect();

    assert_eq!(
        summary[0],
        ("bar", vec!["DP-1", "HDMI-A-1"], ModuleRole::Root)
    );
    assert_eq!(
        summary[1],
        ("clock", vec!["DP-1", "HDMI-A-1"], ModuleRole::Placed)
    );
    assert_eq!(summary[2], ("bar", vec!["DP-1"], ModuleRole::Root));
    assert_eq!(summary[3], ("clock", vec!["DP-1"], ModuleRole::Placed));
}
