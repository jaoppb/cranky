//! How the app answers `module.stats` from the stats table, the running modules and the outputs.

use super::fakes::RecordingDisplay;
use super::fixtures::{TestApp, harness};
use crate::app::state::stats::signal_name;
use crate::app::test_fakes::FakeRegistry;
use cranky_config::domain::Config;
use cranky_control::domain::{ControlCommand, ControlRequest, ErrorCode, Reply};
use cranky_control::instances::Answer;
use cranky_control::stats::{ModuleEntry, ModuleState, MonitorState, StageStats};
use cranky_events::signals::SignalKind;
use cranky_module_runtime::domain::stats::{PassEnd, PassTimings, Segment, Stage, StatsKey};
use cranky_module_runtime::test_support::{record_pass, record_refresh};
use cranky_primitives::geometry::Scale;
use cranky_primitives::{BarName, ModuleId, ModuleKey, MonitorId};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::oneshot;

const MILLI: Duration = Duration::from_millis(1);

fn key_of(bar: &str, name: &str) -> ModuleKey {
    ModuleKey::from_name(BarName::new(bar).unwrap(), name)
}

/// An app whose running modules are `main/<name>` for each of `running`, and whose connected
/// outputs are `outputs`.
fn app_running(running: &[&str], outputs: &[&str]) -> TestApp {
    let app = harness(Config::default(), FakeRegistry::default()).app;
    let scales = outputs
        .iter()
        .map(|output| (MonitorId::new(*output), Scale::new(1.0)))
        .collect();
    app.hub().monitor_scales_tx().send(scales).unwrap();
    let mut app = app;
    set_running(&mut app, running);
    app
}

/// Makes `main/<name>` for each of `running` the modules the registry holds.
fn set_running(app: &mut TestApp, running: &[&str]) {
    let keys: HashMap<ModuleId, ModuleKey> = running
        .iter()
        .zip(0..)
        .map(|(name, id)| (ModuleId::new(id), key_of("main", name)))
        .collect();
    app.read_model.set_module_keys(keys);
}

/// Records a pass of the module `key` on `output`.
fn pass(app: &TestApp, key: &ModuleKey, pass: (&str, PassTimings, PassEnd)) {
    let entry = app.deps.handles().stats().entry(&StatsKey::from(key));
    record_pass(&entry, &MonitorId::new(pass.0), (&pass.1, pass.2));
}

fn script(millis: u32) -> PassTimings {
    PassTimings::default().with(Segment::Script, Duration::from_millis(u64::from(millis)))
}

/// Asks `app` for the stats of `name`, or of every module, and returns what it answers with.
fn ask(app: &mut TestApp, name: Option<&str>) -> Option<Reply> {
    let (reply_tx, mut reply_rx) = oneshot::channel();
    let command = ControlCommand::ModuleStats(name.map(str::to_owned));
    let mut display = RecordingDisplay::new();
    app.handle_control_request(ControlRequest::new(command, reply_tx), &mut display);
    reply_rx.try_recv().ok()
}

fn entries(app: &mut TestApp, name: Option<&str>) -> Vec<ModuleEntry> {
    let Some(Ok(Answer::Stats(answer))) = ask(app, name) else {
        panic!("expected stats");
    };
    answer.modules().to_vec()
}

fn names(entries: &[ModuleEntry]) -> Vec<&str> {
    entries.iter().map(ModuleEntry::module).collect()
}

fn find<'a>(entries: &'a [ModuleEntry], name: &str) -> &'a ModuleEntry {
    entries.iter().find(|entry| entry.module() == name).unwrap()
}

/// Records a rendered pass of `main/<name>` on `DP-1` that spent `millis` in the script.
fn spend(app: &TestApp, name: &str, millis: u32) {
    let pass_end = (script(millis), PassEnd::Rendered);
    pass(app, &key_of("main", name), ("DP-1", pass_end.0, pass_end.1));
}

#[test]
fn test_a_running_module_and_a_connected_output_are_listed_as_such() {
    let mut app = app_running(&["clock", "quiet"], &["DP-1"]);
    let clock = key_of("main", "clock");
    pass(&app, &clock, ("DP-1", script(2), PassEnd::Rendered));
    pass(&app, &clock, ("HDMI-A-1", script(1), PassEnd::Skipped));
    let table = app.deps.handles().stats();
    let _entry = table.entry(&StatsKey::from(&key_of("main", "quiet")));

    let listed = entries(&mut app, None);

    let clock = find(&listed, "main/clock");
    assert_eq!(clock.state(), &ModuleState::Running);
    assert_eq!(clock.monitors()["DP-1"].state(), &MonitorState::Connected);
    assert_eq!(
        clock.monitors()["HDMI-A-1"].state(),
        &MonitorState::Disconnected
    );
    let quiet = find(&listed, "main/quiet");
    assert_eq!(quiet.state(), &ModuleState::Running);
    assert!(quiet.monitors().is_empty(), "no zero row for an output");
    assert_eq!(quiet.renders(), 0);
}

#[test]
fn test_a_row_carries_counters_ages_and_only_the_stages_that_were_sampled() {
    let mut app = app_running(&["clock"], &["DP-1"]);
    let clock = key_of("main", "clock");
    pass(&app, &clock, ("DP-1", script(2), PassEnd::Skipped));
    let timings = script(3).with(Segment::Layout, MILLI * 4);
    pass(&app, &clock, ("DP-1", timings, PassEnd::Rendered));

    let listed = entries(&mut app, Some("clock"));

    let row = &listed[0].monitors()["DP-1"];
    assert_eq!((row.renders(), row.skipped()), (2, 1));
    assert!(row.last_render_age_ms().is_some() && row.last_change_age_ms().is_some());
    let stages = row.stages();
    assert_eq!(stages.get("script"), Some(&StageStats::new(2, 5000, 3000)));
    assert_eq!(stages.get("layout"), Some(&StageStats::new(1, 4000, 4000)));
    assert!(!stages.contains_key("diff"), "no sample, no key");
}

#[test]
fn test_the_refreshes_are_listed_by_signal_name() {
    let mut app = app_running(&["clock"], &["DP-1"]);
    let entry = app
        .deps
        .handles()
        .stats()
        .entry(&StatsKey::from(&key_of("main", "clock")));
    record_refresh(&entry, &[SignalKind::Time, SignalKind::Bars]);
    record_refresh(&entry, &[SignalKind::Time]);

    let listed = entries(&mut app, None);

    let refreshes = listed[0].refreshes();
    assert_eq!(refreshes.len(), 3);
    assert_eq!((refreshes["time"], refreshes["bars"]), (2, 1));
    assert_eq!(refreshes["surfaces"], refreshes["bars"]);
}

#[test]
fn test_a_skipped_only_row_has_no_last_change() {
    let mut app = app_running(&["clock"], &["DP-1"]);
    let skipped = ("DP-1", script(1), PassEnd::Skipped);
    pass(&app, &key_of("main", "clock"), skipped);

    let listed = entries(&mut app, None);

    let row = &listed[0].monitors()["DP-1"];
    assert!(row.last_render_age_ms().is_some());
    assert_eq!(row.last_change_age_ms(), None);
}

#[test]
fn test_the_sort_is_running_first_then_parent_time_then_name() {
    let mut app = app_running(&["fast", "slow", "alpha", "beta"], &["DP-1"]);
    for (name, millis) in [("fast", 10), ("slow", 40), ("alpha", 20), ("beta", 20)] {
        spend(&app, name, millis);
    }
    spend(&app, "dropped", 900);
    let child = script(5).with(Segment::LayoutTree, MILLI * 5000);
    pass(
        &app,
        &key_of("main", "child"),
        ("DP-1", child, PassEnd::Rendered),
    );

    let listed = entries(&mut app, None);

    assert_eq!(
        names(&listed),
        [
            "main/slow",
            "main/alpha",
            "main/beta",
            "main/fast",
            "main/dropped",
            "main/child"
        ]
    );
    let running = listed.iter().take_while(|entry| entry.state().is_running());
    assert_eq!(running.count(), 4);
}

#[test]
fn test_an_unloaded_module_sorts_after_every_running_one_and_its_totals_continue() {
    let mut app = app_running(&["clock", "weather"], &["DP-1"]);
    spend(&app, "clock", 100);
    spend(&app, "weather", 1);
    let before = entries(&mut app, None);
    assert_eq!(names(&before), ["main/clock", "main/weather"]);

    set_running(&mut app, &["weather"]);
    let dropped = entries(&mut app, None);

    assert_eq!(names(&dropped), ["main/weather", "main/clock"]);
    assert_eq!(dropped[1].state(), &ModuleState::Unloaded);

    set_running(&mut app, &["clock", "weather"]);
    let added_back = entries(&mut app, None);

    let clock = &added_back[0];
    assert_eq!(
        (clock.module(), clock.state()),
        ("main/clock", &ModuleState::Running)
    );
    assert_eq!(clock.total_us(), before[0].total_us());
    assert!(clock.since_ms() >= before[0].since_ms());
}

#[test]
fn test_a_name_selects_that_module_in_every_bar() {
    let mut app = app_running(&["clock"], &["DP-1"]);
    for bar in ["main", "side"] {
        let rendered = ("DP-1", script(1), PassEnd::Rendered);
        pass(&app, &key_of(bar, "clock"), rendered);
    }
    spend(&app, "other", 1);

    let listed = entries(&mut app, Some("clock"));

    assert_eq!(names(&listed), ["main/clock", "side/clock"]);
    assert_eq!(listed[1].state(), &ModuleState::Unloaded);
}

#[test]
fn test_a_name_with_no_entry_is_an_unknown_module() {
    let mut app = app_running(&["clock"], &["DP-1"]);
    spend(&app, "clock", 1);

    let error = ask(&mut app, Some("x")).unwrap().unwrap_err();

    assert_eq!(error.code(), ErrorCode::UnknownModule.as_str());
    assert_eq!(error.message(), "no module called \"x\" has stats");
    assert!(ask(&mut app, None).unwrap().is_ok());
}

#[test]
fn test_a_stats_query_renders_nothing() {
    let mut app = app_running(&["clock"], &["DP-1"]);
    let (reply_tx, _reply_rx) = oneshot::channel();
    let command = ControlCommand::ModuleStats(None);
    let mut display = RecordingDisplay::new();

    app.handle_control_request(ControlRequest::new(command, reply_tx), &mut display);

    assert!(display.calls().lock().unwrap().is_empty());
}

#[test]
fn test_every_signal_has_its_own_lower_case_name() {
    let names = [
        (SignalKind::Time, "time"),
        (SignalKind::Hyprland, "hyprland"),
        (SignalKind::DBus, "dbus"),
        (SignalKind::Systray, "systray"),
        (SignalKind::Metrics, "metrics"),
        (SignalKind::Mpris, "mpris"),
        (SignalKind::Battery, "battery"),
        (SignalKind::Brightness, "brightness"),
        (SignalKind::Audio, "audio"),
        (SignalKind::Notifications, "notifications"),
        (SignalKind::Bars, "bars"),
    ];
    for (signal, name) in names {
        assert_eq!(signal_name(signal), name);
    }
}

/// How long a test waits for a stage to be old enough to be reported.
const LONG_ENOUGH: Duration = Duration::from_millis(80);

/// Marks `main/<name>` as in `stage` until the guard is dropped.
fn in_stage(
    app: &TestApp,
    name: &str,
    stage: Stage,
) -> cranky_module_runtime::domain::stats::StageGuard {
    app.deps
        .handles()
        .stats()
        .entry(&StatsKey::from(&key_of("main", name)))
        .enter(stage)
}

#[test]
fn test_a_stage_past_the_threshold_is_in_stage_with_its_name_and_a_growing_age() {
    let mut app = app_running(&["clock"], &["DP-1"]);
    let _stage = in_stage(&app, "clock", Stage::Layout);
    std::thread::sleep(LONG_ENOUGH);

    let first = entries(&mut app, None)[0].clone();
    std::thread::sleep(MILLI * 20);
    let second = entries(&mut app, None)[0].clone();

    assert_eq!(first.state(), &ModuleState::InStage);
    assert_eq!(first.stage(), Some("layout"));
    assert!(first.stage_age_ms().unwrap() >= 80);
    assert!(second.stage_age_ms().unwrap() > first.stage_age_ms().unwrap());
}

#[test]
fn test_a_stage_younger_than_the_threshold_leaves_the_module_running_with_no_stage() {
    let mut app = app_running(&["clock"], &["DP-1"]);
    let _stage = in_stage(&app, "clock", Stage::Script);

    let listed = entries(&mut app, None);

    assert_eq!(listed[0].state(), &ModuleState::Running);
    assert_eq!((listed[0].stage(), listed[0].stage_age_ms()), (None, None));
}

#[test]
fn test_a_module_that_left_its_stage_is_running_again() {
    let mut app = app_running(&["clock"], &["DP-1"]);
    drop(in_stage(&app, "clock", Stage::Refresh));
    std::thread::sleep(LONG_ENOUGH);

    let listed = entries(&mut app, None);

    assert_eq!(listed[0].state(), &ModuleState::Running);
    assert_eq!(listed[0].stage(), None);
}

#[test]
fn test_dead_and_unloaded_win_over_a_long_stage() {
    let mut app = app_running(&["gone", "clock"], &["DP-1"]);
    let _gone = in_stage(&app, "gone", Stage::Script);
    let _dropped = in_stage(&app, "dropped", Stage::Script);
    app.dead.insert(StatsKey::from(&key_of("main", "gone")));
    std::thread::sleep(LONG_ENOUGH);

    let listed = entries(&mut app, None);

    assert_eq!(find(&listed, "main/gone").state(), &ModuleState::Dead);
    assert_eq!(
        find(&listed, "main/dropped").state(),
        &ModuleState::Unloaded
    );
    assert_eq!(find(&listed, "main/gone").stage(), None);
}

#[test]
fn test_the_view_answers_from_the_published_modules_without_the_app() {
    let app = app_running(&["clock"], &["DP-1"]);
    app.publish_stats_view();
    let source = app.stats_source();
    let _stage = in_stage(&app, "clock", Stage::Paint);
    std::thread::sleep(LONG_ENOUGH);

    // The answer comes from another thread, with no access to the app: what a frozen app leaves.
    let reply = std::thread::spawn(move || source.stats(None))
        .join()
        .unwrap();

    let Ok(Answer::Stats(answer)) = reply else {
        panic!("expected stats");
    };
    assert_eq!(answer.modules()[0].state(), &ModuleState::InStage);
    assert_eq!(answer.modules()[0].stage(), Some("paint"));
}
