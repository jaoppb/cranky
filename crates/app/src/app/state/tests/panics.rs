//! How the app treats a module task the registry reports as panicked: it logs it, publishes it
//! and marks the module dead, until a reload brings the module back.

use super::fakes::RecordingDisplay;
use super::fixtures::{TestApp, harness};
use crate::app::crash::{CrashEntry, CrashOutcome, record_crash_entry};
use crate::app::state::run_loop::{Queued, SignalReceivers, Wakeup};
use crate::app::test_fakes::FakeRegistry;
use cranky_config::domain::Config;
use cranky_control::domain::{ControlCommand, ControlRequest, Reply};
use cranky_control::instances::Answer;
use cranky_control::stats::ModuleState;
use cranky_module_runtime::domain::stats::StatsKey;
use cranky_module_runtime::ports::{ModulePanic, ModuleRegistryPort as _};
use cranky_primitives::{BarName, ModuleId, ModuleKey, ModuleName, ModuleSite};
use cranky_test_utils::capture_logs;
use std::collections::HashMap;
use tokio::sync::oneshot;

fn key_of(bar: &str, name: &str) -> ModuleKey {
    ModuleKey::from_name(BarName::new(bar).unwrap(), name)
}

/// An app whose registry holds `main/clock` as module 1 and a second `main/clock` as module 2
/// (another variant's copy), `main/weather` as module 3; each has a stats entry.
fn app_with_modules() -> (TestApp, tokio::sync::mpsc::UnboundedSender<ModulePanic>) {
    let mut registry = FakeRegistry::default();
    let reports = registry.panic_tx.clone();
    registry.module_keys = HashMap::from([
        (ModuleId::new(1), key_of("main", "clock")),
        (ModuleId::new(2), key_of("main", "clock")),
        (ModuleId::new(3), key_of("main", "weather")),
    ]);
    let app = harness(Config::default(), registry).app;
    let mut app = app;
    app.read_model.set_module_keys(app.registry.module_keys());
    for name in ["clock", "weather"] {
        let _entry = app
            .deps
            .handles()
            .stats()
            .entry(&StatsKey::from(&key_of("main", name)));
    }
    (app, reports)
}

fn panicked(id: u32) -> ModulePanic {
    ModulePanic::new(ModuleId::new(id), "boom".to_owned())
}

fn states(app: &mut TestApp) -> Vec<(String, ModuleState)> {
    let (reply_tx, mut reply_rx) = oneshot::channel();
    let command = ControlCommand::ModuleStats(None);
    let mut display = RecordingDisplay::new();
    app.handle_control_request(ControlRequest::new(command, reply_tx), &mut display);
    let Some(Ok(Answer::Stats(answer))) = reply_rx.try_recv().ok().map(|reply: Reply| reply) else {
        panic!("expected stats");
    };
    let mut listed: Vec<_> = answer
        .modules()
        .iter()
        .map(|entry| (entry.module().to_owned(), entry.state().clone()))
        .collect();
    listed.sort_by(|left, right| left.0.cmp(&right.0));
    listed
}

fn errors(app: &TestApp) -> HashMap<ModuleSite, String> {
    app.hub().module_errors_rx().borrow().clone()
}

#[test]
fn test_a_panicked_module_is_logged_published_and_dead() {
    let logs = capture_logs(|| {
        let (mut app, _reports) = app_with_modules();

        app.handle_module_panic(&panicked(3));

        assert_eq!(
            states(&mut app),
            [
                ("main/clock".to_owned(), ModuleState::Running),
                ("main/weather".to_owned(), ModuleState::Dead)
            ]
        );
        let site = ModuleSite::new(None, key_of("main", "weather"));
        assert_eq!(errors(&app)[&site], "panicked: boom");
    });
    assert!(logs.contains("ERROR"), "{logs}");
    assert!(logs.contains("main/weather"), "{logs}");
    assert!(logs.contains("boom"), "{logs}");
}

#[test]
fn test_one_copy_panicking_marks_the_name_dead() {
    let (mut app, _reports) = app_with_modules();

    app.handle_module_panic(&panicked(2));

    assert_eq!(states(&mut app)[0].1, ModuleState::Dead);
}

#[test]
fn test_a_panic_of_an_unknown_module_changes_nothing() {
    let logs = capture_logs(|| {
        let (mut app, _reports) = app_with_modules();

        app.handle_module_panic(&panicked(9));

        assert!(errors(&app).is_empty());
        assert!(
            states(&mut app)
                .iter()
                .all(|(_, state)| state == &ModuleState::Running)
        );
    });
    assert!(logs.is_empty(), "{logs}");
}

#[test]
fn test_reloading_the_module_clears_its_panic_only() {
    cranky_test_utils::block_on(async {
        let (mut app, _reports) = app_with_modules();
        app.handle_module_panic(&panicked(1));
        app.handle_module_panic(&panicked(3));
        let deps = app.deps.clone();

        app.reload_module(&ModuleName::new("clock"), &deps).unwrap();

        assert_eq!(
            states(&mut app),
            [
                ("main/clock".to_owned(), ModuleState::Running),
                ("main/weather".to_owned(), ModuleState::Dead)
            ]
        );
        let remaining: Vec<_> = errors(&app).keys().map(|site| site.key().clone()).collect();
        assert_eq!(remaining, [key_of("main", "weather")]);
    });
}

#[test]
fn test_a_config_reload_clears_every_panic() {
    let (mut app, _reports) = app_with_modules();
    app.handle_module_panic(&panicked(1));
    app.handle_module_panic(&panicked(3));

    app.handle_config_changed(Config::default());

    assert!(errors(&app).is_empty());
    assert!(
        states(&mut app)
            .iter()
            .all(|(_, state)| state != &ModuleState::Dead)
    );
}

#[test]
fn test_a_report_from_the_registry_wakes_the_run_loop() {
    cranky_test_utils::block_on(async {
        let (mut app, reports) = app_with_modules();
        reports.send(panicked(3)).unwrap();
        let mut signals = SignalReceivers::new(app.hub());
        let mut display = RecordingDisplay::new();

        let wakeup = app.next_wakeup(&mut display, &mut signals).await;

        let Wakeup::Queued(Queued::Panic(panic)) = wakeup else {
            panic!("expected a panic report");
        };
        assert_eq!(panic, panicked(3));
    });
}

/// An app whose registry also holds `main/clock` as module `id`, an id no other test uses, since
/// the list of crash entries is process-wide.
fn app_with_clock_as(id: u32) -> TestApp {
    let (mut app, _reports) = app_with_modules();
    app.registry
        .module_keys
        .insert(ModuleId::new(id), key_of("main", "clock"));
    app.read_model.set_module_keys(app.registry.module_keys());
    app
}

fn logged_panic_of(id: u32, entry: Option<CrashOutcome>) -> String {
    capture_logs(|| {
        let mut app = app_with_clock_as(id);
        if let Some(outcome) = entry {
            let label = "main/clock".to_owned();
            record_crash_entry(CrashEntry::new(Some(ModuleId::new(id)), label, outcome));
        }
        app.handle_module_panic(&panicked(id));
    })
}

#[test]
fn test_the_log_names_the_report_of_the_panic() {
    let path = std::path::PathBuf::from("/state/crash-1-2-3.txt");

    let logs = logged_panic_of(9101, Some(CrashOutcome::Written(path)));

    assert!(logs.contains("report=/state/crash-1-2-3.txt"), "{logs}");
}

#[test]
fn test_the_log_says_why_no_report_was_written() {
    let failed = CrashOutcome::NotWritten("write failed: permission denied".to_owned());

    let logs = logged_panic_of(9102, Some(failed));

    assert!(
        logs.contains("report=no report written: write failed: permission denied"),
        "{logs}"
    );
}

#[test]
fn test_the_log_says_when_no_entry_was_recorded() {
    let logs = logged_panic_of(9103, None);

    assert!(
        logs.contains("report=no report written: no entry recorded"),
        "{logs}"
    );
}
