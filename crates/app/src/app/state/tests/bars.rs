//! Which bars a `cranky bar` command targets, and how the bar states follow the config and the
//! outputs.

use super::fakes::RecordingDisplay;
use super::fixtures::{TestApp, app_over, harness};
use super::reload::bar_and_clock;
use crate::app::state::bars::BarWorld;
use cranky_config::adapters::dto::ConfigDto;
use cranky_config::domain::{Config, Visibility};
use cranky_config::ports::FontValidatorPort;
use cranky_control::domain::{
    BarSelector, BarVerb, ControlCommand, ControlRequest, ErrorReply, Reply,
};
use cranky_control::messages::ControlEvent;
use cranky_events::signals::{BarSite, BarState, BarStatesMap, HyprlandState, SignalHub};
use cranky_primitives::geometry::Scale;
use cranky_primitives::{BarName, ModuleId, ModuleSite, MonitorId};
use cranky_render::vdom::domain::BarVerb as BarVerbForScript;
use cranky_render::vdom::domain::{BarCommand, BarMonitors, UiCommand};
use cranky_test_utils::capture_logs;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::oneshot;

struct AnyFont;

impl FontValidatorPort for AnyFont {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

/// `main` and `side` shown, `drawer` hidden at start, `edge` only on DP-2.
fn config() -> Config {
    let toml = r#"
        [bar.main]
        module = "bar"
        [bar.side]
        module = "bar"
        edge = "left"
        [bar.drawer]
        module = "bar"
        visible = false
        exclusive = false
        layer = "overlay"
        [bar.edge]
        module = "bar"
        edge = "bottom"
        monitors = ["DP-2"]
    "#;
    toml::from_str::<ConfigDto>(toml)
        .unwrap()
        .into_domain(&AnyFont)
        .unwrap()
}

fn outputs() -> Vec<MonitorId> {
    vec![MonitorId::new("DP-1"), MonitorId::new("DP-2")]
}

fn site(bar: &str, output: &str) -> BarSite {
    BarSite::new(BarName::new(bar).unwrap(), MonitorId::new(output))
}

fn state(visibility: Visibility) -> BarState {
    BarState::new(visibility)
}

fn selector(names: &[&str], monitors: &[&str]) -> BarSelector {
    let owned = |list: &[&str]| list.iter().map(|item| (*item).to_owned()).collect();
    BarSelector::new(owned(names), owned(monitors))
}

/// The states the config alone gives on `outputs()`.
fn seeded() -> BarStatesMap {
    BarWorld::new(&config(), &outputs(), &HashMap::new()).reconcile()
}

fn plan(
    current: &BarStatesMap,
    verb: BarVerb,
    chosen: &BarSelector,
) -> Result<BarStatesMap, ErrorReply> {
    BarWorld::new(&config(), &outputs(), current).plan(verb, chosen)
}

#[test]
fn test_the_states_are_seeded_from_the_configured_visibility_where_a_bar_is_placed() {
    let states = seeded();

    assert_eq!(states.len(), 7);
    assert_eq!(states[&site("main", "DP-1")], state(Visibility::Shown));
    assert_eq!(states[&site("drawer", "DP-2")], state(Visibility::Hidden));
    assert!(states.contains_key(&site("edge", "DP-2")));
    assert!(
        !states.contains_key(&site("edge", "DP-1")),
        "a bar is not placed on an output its monitors exclude"
    );
}

#[test]
fn test_reconciling_keeps_what_a_bar_is_doing_and_drops_what_is_gone() {
    let mut current = seeded();
    current.insert(site("drawer", "DP-1"), state(Visibility::Shown));
    current.insert(site("main", "DP-1"), state(Visibility::Hidden));
    current.insert(site("gone", "DP-1"), state(Visibility::Shown));
    current.insert(site("main", "DP-9"), state(Visibility::Hidden));

    let states = BarWorld::new(&config(), &outputs(), &current).reconcile();

    assert_eq!(states[&site("drawer", "DP-1")], state(Visibility::Shown));
    assert_eq!(states[&site("main", "DP-1")], state(Visibility::Hidden));
    assert!(!states.contains_key(&site("gone", "DP-1")));
    assert!(
        !states.contains_key(&site("main", "DP-9")),
        "an output that disappeared is forgotten"
    );
    assert_eq!(states[&site("main", "DP-2")], state(Visibility::Shown));
}

#[test]
fn test_an_output_that_appears_starts_from_the_configured_value() {
    let two = outputs();
    let mut three = outputs();
    three.push(MonitorId::new("DP-3"));
    let before = BarWorld::new(&config(), &two, &HashMap::new()).reconcile();

    let after = BarWorld::new(&config(), &three, &before).reconcile();

    assert_eq!(after[&site("main", "DP-3")], state(Visibility::Shown));
    assert_eq!(after[&site("drawer", "DP-3")], state(Visibility::Hidden));
}

#[test]
fn test_hiding_with_no_name_targets_only_the_bars_configured_shown() {
    let planned = plan(&seeded(), BarVerb::Hide, &selector(&[], &[])).unwrap();

    assert_eq!(planned[&site("main", "DP-1")], state(Visibility::Hidden));
    assert_eq!(planned[&site("side", "DP-2")], state(Visibility::Hidden));
    assert_eq!(planned[&site("edge", "DP-2")], state(Visibility::Hidden));
    assert_eq!(planned[&site("drawer", "DP-1")], state(Visibility::Hidden));
}

#[test]
fn test_showing_with_no_name_never_opens_a_bar_meant_to_open_on_demand() {
    let hidden = plan(&seeded(), BarVerb::Hide, &selector(&[], &[])).unwrap();

    let planned = plan(&hidden, BarVerb::Show, &selector(&[], &[])).unwrap();

    assert_eq!(planned[&site("main", "DP-1")], state(Visibility::Shown));
    assert_eq!(planned[&site("drawer", "DP-1")], state(Visibility::Hidden));
}

#[test]
fn test_a_bar_that_starts_hidden_is_reached_by_name_and_only_on_the_named_output() {
    let planned = plan(&seeded(), BarVerb::Show, &selector(&["drawer"], &["DP-2"])).unwrap();

    assert_eq!(planned[&site("drawer", "DP-2")], state(Visibility::Shown));
    assert_eq!(planned[&site("drawer", "DP-1")], state(Visibility::Hidden));
    assert_eq!(planned[&site("main", "DP-2")], state(Visibility::Shown));
}

#[test]
fn test_hiding_or_showing_a_bar_already_there_changes_nothing() {
    let current = seeded();

    assert_eq!(
        plan(&current, BarVerb::Show, &selector(&["main"], &[])).unwrap(),
        current
    );
    assert_eq!(
        plan(&current, BarVerb::Hide, &selector(&["drawer"], &[])).unwrap(),
        current
    );
}

#[test]
fn test_a_named_bar_is_skipped_on_an_output_its_monitors_exclude() {
    let planned = plan(&seeded(), BarVerb::Hide, &selector(&["edge"], &[])).unwrap();

    assert_eq!(planned[&site("edge", "DP-2")], state(Visibility::Hidden));
    assert!(!planned.contains_key(&site("edge", "DP-1")));
    let alone = plan(&seeded(), BarVerb::Hide, &selector(&["edge"], &["DP-1"])).unwrap();
    assert_eq!(
        alone,
        seeded(),
        "nothing to do on the excluded output is not an error"
    );
}

#[test]
fn test_toggle_shows_every_target_when_any_is_hidden() {
    let mut current = seeded();
    current.insert(site("main", "DP-1"), state(Visibility::Hidden));
    current.insert(site("main", "DP-2"), state(Visibility::Shown));

    let planned = plan(&current, BarVerb::Toggle, &selector(&["main"], &[])).unwrap();

    assert_eq!(planned[&site("main", "DP-1")], state(Visibility::Shown));
    assert_eq!(planned[&site("main", "DP-2")], state(Visibility::Shown));
}

#[test]
fn test_toggle_hides_every_target_when_all_are_shown() {
    let mut current = seeded();
    current.insert(site("main", "DP-1"), state(Visibility::Shown));
    current.insert(site("main", "DP-2"), state(Visibility::Shown));

    let planned = plan(&current, BarVerb::Toggle, &selector(&["main"], &[])).unwrap();

    assert_eq!(planned[&site("main", "DP-1")], state(Visibility::Hidden));
    assert_eq!(planned[&site("main", "DP-2")], state(Visibility::Hidden));
}

#[test]
fn test_an_unknown_bar_rejects_the_whole_command() {
    let error = plan(&seeded(), BarVerb::Hide, &selector(&["main", "nope"], &[])).unwrap_err();

    assert_eq!(error.code(), "unknown_bar");
    assert!(error.message().contains("nope"), "{}", error.message());
    let invalid = plan(&seeded(), BarVerb::Hide, &selector(&["not valid!"], &[])).unwrap_err();
    assert_eq!(invalid.code(), "unknown_bar");
}

#[test]
fn test_an_unknown_output_rejects_the_whole_command() {
    let error = plan(
        &seeded(),
        BarVerb::Hide,
        &selector(&["main"], &["DP-1", "DP-9"]),
    )
    .unwrap_err();

    assert_eq!(error.code(), "unknown_monitor");
    assert!(error.message().contains("DP-9"), "{}", error.message());
}

/// Sends `command` to an app whose hub knows `outputs()` and holds `seeded()`, and returns the
/// reply with the states left on the hub.
fn send(command: ControlCommand) -> (Reply, BarStatesMap, bool) {
    cranky_test_utils::block_on(async {
        let mut app = harness(config(), bar_and_clock()).app;
        let hub = app.hub().clone();
        hub.monitor_scales_tx().send(scales()).unwrap();
        app.reconcile_bar_states();
        app.advance_holds(&mut RecordingDisplay::new());
        let mut changes = hub.bars_rx();
        changes.borrow_and_update();
        let (reply_tx, mut reply_rx) = oneshot::channel();

        app.handle_control_request(
            ControlRequest::new(command, reply_tx),
            &mut RecordingDisplay::new(),
        );
        app.advance_holds(&mut RecordingDisplay::new());

        let published = changes.has_changed().unwrap();
        let states = hub.bars_rx().borrow().clone();
        (reply_rx.try_recv().unwrap(), states, published)
    })
}

#[test]
fn test_a_bar_command_is_answered_and_published_on_the_hub() {
    let command = ControlCommand::Bar(BarVerb::Show, selector(&["drawer"], &["DP-1"]));

    let (reply, states, published) = send(command);

    assert!(reply.is_ok());
    assert!(published);
    assert_eq!(states[&site("drawer", "DP-1")], state(Visibility::Shown));
    assert_eq!(states[&site("drawer", "DP-2")], state(Visibility::Hidden));
}

#[test]
fn test_a_rejected_bar_command_leaves_the_hub_untouched() {
    let command = ControlCommand::Bar(BarVerb::Hide, selector(&["main", "nope"], &[]));

    let (reply, states, published) = send(command);

    assert_eq!(reply.unwrap_err().code(), "unknown_bar");
    assert!(!published);
    assert_eq!(states[&site("main", "DP-1")], state(Visibility::Shown));
}

#[test]
fn test_a_command_that_changes_nothing_does_not_wake_the_readers() {
    let (reply, _states, published) =
        send(ControlCommand::Bar(BarVerb::Show, selector(&["main"], &[])));

    assert!(reply.is_ok());
    assert!(!published);
}

/// An app that knows `outputs()` and has been told to show `drawer`.
fn app_with_drawer_shown() -> (TestApp, Arc<SignalHub>) {
    let (mut app, hub) = app_over(config(), bar_and_clock());
    hub.monitor_scales_tx().send(scales()).unwrap();
    app.reconcile_bar_states();
    app.advance_holds(&mut RecordingDisplay::new());
    let (reply_tx, _reply_rx) = oneshot::channel();
    let command = ControlCommand::Bar(BarVerb::Show, selector(&["drawer"], &[]));
    let request = ControlRequest::new(command, reply_tx);
    app.handle_control_request(request, &mut RecordingDisplay::new());
    app.advance_holds(&mut RecordingDisplay::new());
    (app, hub)
}

fn scales() -> HashMap<MonitorId, Scale> {
    let known = outputs().into_iter();
    known.map(|output| (output, Scale::new(1.0))).collect()
}

#[test]
fn test_a_config_reload_keeps_what_the_bars_were_told_even_when_visible_changed() {
    cranky_test_utils::block_on(async {
        let (mut app, hub) = app_with_drawer_shown();
        let toml =
            "[bar.main]\nmodule = \"bar\"\n[bar.drawer]\nmodule = \"bar\"\nvisible = false\n";
        let reloaded = toml::from_str::<ConfigDto>(toml).unwrap();

        app.handle_config_changed(reloaded.into_domain(&AnyFont).unwrap());
        app.advance_holds(&mut RecordingDisplay::new());

        let states = hub.bars_rx().borrow().clone();
        assert_eq!(states[&site("drawer", "DP-1")], state(Visibility::Shown));
        assert!(
            !states.contains_key(&site("side", "DP-1")),
            "a removed bar is forgotten"
        );
    });
}

/// Asks the app to hide `sites`, as the adapter does when Escape reaches a bar, and returns the
/// states left on the hub.
fn hide_at(sites: &[BarSite]) -> (BarStatesMap, bool) {
    cranky_test_utils::block_on(async {
        let (mut app, hub) = app_over(config(), bar_and_clock());
        hub.monitor_scales_tx().send(scales()).unwrap();
        app.reconcile_bar_states();
        app.advance_holds(&mut RecordingDisplay::new());
        let mut changes = hub.bars_rx();
        changes.borrow_and_update();

        let hides = sites.iter().cloned().map(UiCommand::HideBar).collect();
        app.run_display_commands(hides, &mut RecordingDisplay::new());
        app.advance_holds(&mut RecordingDisplay::new());

        let published = changes.has_changed().unwrap();
        (hub.bars_rx().borrow().clone(), published)
    })
}

#[test]
fn test_a_dismissal_hides_exactly_the_bar_on_the_output_that_asked() {
    let (states, published) = hide_at(&[site("main", "DP-1")]);

    assert!(published);
    assert_eq!(states[&site("main", "DP-1")], state(Visibility::Hidden));
    assert_eq!(states[&site("main", "DP-2")], state(Visibility::Shown));
    assert_eq!(states[&site("side", "DP-1")], state(Visibility::Shown));
}

#[test]
fn test_a_dismissal_of_a_bar_the_config_lacks_or_one_already_hidden_changes_nothing() {
    let (states, published) = hide_at(&[site("gone", "DP-1"), site("drawer", "DP-1")]);

    assert!(!published);
    assert_eq!(states, seeded());
}

/// What `command`, sent by the module with id 7, leaves on the hub of an app that has the bars
/// seeded on both outputs, with `focused` the focused output when given, and the errors of the
/// modules.
fn run_module_command(
    command: BarCommand,
    focused: Option<&str>,
) -> (BarStatesMap, HashMap<ModuleSite, String>) {
    cranky_test_utils::block_on(async {
        let mut registry = bar_and_clock();
        let clock_key = super::fixtures::key("clock");
        registry.module_keys = HashMap::from([(ModuleId::new(7), clock_key)]);
        let (mut app, hub) = app_over(config(), registry);
        hub.monitor_scales_tx().send(scales()).unwrap();
        if let Some(name) = focused {
            focus(&hub, name);
        }
        app.reconcile_bar_states();
        app.advance_holds(&mut RecordingDisplay::new());
        let request = UiCommand::Bar {
            command,
            origin: ModuleId::new(7),
        };
        app.run_display_commands(vec![request], &mut RecordingDisplay::new());
        app.advance_holds(&mut RecordingDisplay::new());
        let states = hub.bars_rx().borrow().clone();
        let errors = hub.module_errors_rx().borrow().clone();
        (states, errors)
    })
}

/// Makes `name` the focused output of the Hyprland state on `hub`.
fn focus(hub: &SignalHub, name: &str) {
    use cranky_events::state::workspaces::{Monitor, MonitorName, WorkspaceId};
    let monitor = Monitor::new(MonitorName::new(name), WorkspaceId::new(1), None);
    let monitors = std::collections::BTreeMap::from([(MonitorName::new(name), monitor)]);
    let state = HyprlandState::new(
        std::collections::BTreeMap::new(),
        monitors,
        Some(MonitorName::new(name)),
    );
    hub.hyprland_tx().send(state).unwrap();
}

fn bar_command(verb: BarVerbForScript, name: &str, monitors: Option<BarMonitors>) -> BarCommand {
    BarCommand::new(verb, name.to_string(), monitors)
}

#[test]
fn test_a_module_shows_a_hidden_bar_only_on_the_outputs_it_names() {
    let named = Some(BarMonitors::Named(vec!["DP-2".into()]));
    let (states, errors) =
        run_module_command(bar_command(BarVerbForScript::Show, "drawer", named), None);

    assert!(errors.is_empty());
    assert_eq!(states[&site("drawer", "DP-2")], state(Visibility::Shown));
    assert_eq!(states[&site("drawer", "DP-1")], state(Visibility::Hidden));
}

#[test]
fn test_a_module_command_for_all_outputs_acts_on_every_one() {
    let all = Some(BarMonitors::All);
    let (states, _errors) =
        run_module_command(bar_command(BarVerbForScript::Show, "drawer", all), None);

    assert_eq!(states[&site("drawer", "DP-1")], state(Visibility::Shown));
    assert_eq!(states[&site("drawer", "DP-2")], state(Visibility::Shown));
}

#[test]
fn test_a_module_command_without_outputs_acts_on_the_focused_one() {
    let (states, _errors) = run_module_command(
        bar_command(
            BarVerbForScript::Toggle,
            "drawer",
            Some(BarMonitors::Focused),
        ),
        Some("DP-1"),
    );

    assert_eq!(states[&site("drawer", "DP-1")], state(Visibility::Shown));
    assert_eq!(states[&site("drawer", "DP-2")], state(Visibility::Hidden));
}

#[test]
fn test_a_bar_the_config_lacks_is_an_error_of_the_module_that_asked() {
    let (states, errors) = run_module_command(
        bar_command(BarVerbForScript::Show, "gone", Some(BarMonitors::All)),
        None,
    );

    assert_eq!(states, seeded());
    let origin = ModuleSite::new(None, super::fixtures::key("clock"));
    assert_eq!(
        errors.get(&origin).map(String::as_str),
        Some("no bar called \"gone\" is configured")
    );
}

#[test]
fn test_a_configured_bar_missing_from_a_named_output_is_skipped_without_an_error() {
    let named = Some(BarMonitors::Named(vec!["DP-1".into()]));
    let (states, errors) =
        run_module_command(bar_command(BarVerbForScript::Show, "edge", named), None);

    assert!(errors.is_empty());
    assert_eq!(states, seeded());
}

/// What `command` makes an app that knows `outputs()` announce to its control subscribers.
fn announced_by(command: ControlCommand) -> Vec<ControlEvent> {
    cranky_test_utils::block_on(async {
        let mut app = harness(config(), bar_and_clock()).app;
        app.hub().monitor_scales_tx().send(scales()).unwrap();
        app.reconcile_bar_states();
        app.advance_holds(&mut RecordingDisplay::new());
        let (events_tx, mut events_rx) = tokio::sync::broadcast::channel(16);
        app.set_control_events(events_tx);
        let (reply_tx, _reply_rx) = oneshot::channel();

        app.handle_control_request(
            ControlRequest::new(command, reply_tx),
            &mut RecordingDisplay::new(),
        );
        app.advance_holds(&mut RecordingDisplay::new());

        let mut events = Vec::new();
        while let Ok(event) = events_rx.try_recv() {
            events.push(event);
        }
        events
    })
}

fn hidden_event(bar: &str, output: &str) -> ControlEvent {
    ControlEvent::BarVisibility {
        bar: bar.to_owned(),
        output: output.to_owned(),
        visible: false,
    }
}

fn shown_event(bar: &str, output: &str) -> ControlEvent {
    ControlEvent::BarVisibility {
        bar: bar.to_owned(),
        output: output.to_owned(),
        visible: true,
    }
}

#[test]
fn test_hiding_bars_announces_each_one_that_changed_in_order() {
    let events = announced_by(ControlCommand::Bar(
        BarVerb::Hide,
        selector(&["side", "main"], &[]),
    ));

    assert_eq!(
        events,
        vec![
            hidden_event("main", "DP-1"),
            hidden_event("main", "DP-2"),
            hidden_event("side", "DP-1"),
            hidden_event("side", "DP-2"),
        ]
    );
}

#[test]
fn test_showing_a_hidden_bar_announces_it_shown() {
    let events = announced_by(ControlCommand::Bar(
        BarVerb::Show,
        selector(&["drawer"], &["DP-2"]),
    ));

    assert_eq!(events, vec![shown_event("drawer", "DP-2")]);
}

#[test]
fn test_a_command_that_changes_nothing_announces_nothing() {
    let shown = announced_by(ControlCommand::Bar(BarVerb::Show, selector(&["main"], &[])));
    let rejected = announced_by(ControlCommand::Bar(BarVerb::Hide, selector(&["nope"], &[])));

    assert!(shown.is_empty() && rejected.is_empty());
}

/// `drawer` hidden at start and placed only on DP-2 and DP-3, so DP-1 is a focused output it is
/// not on.
fn fallback_config() -> Config {
    let toml = r#"
        [bar.drawer]
        module = "bar"
        visible = false
        monitors = ["DP-2", "DP-3"]
        [bar.nowhere]
        module = "bar"
        monitors = ["HDMI-*"]
    "#;
    toml::from_str::<ConfigDto>(toml)
        .unwrap()
        .into_domain(&AnyFont)
        .unwrap()
}

/// The sites `fallback_config` places `drawer` on.
fn drawer_sites() -> [BarSite; 2] {
    [site("drawer", "DP-2"), site("drawer", "DP-3")]
}

/// An app over `fallback_config` that knows DP-1 to DP-3, with `focused` the focused output when
/// given, and a drawer doing `before` on its sites.
fn app_aiming_at(before: [Visibility; 2], focused: Option<&str>) -> (TestApp, Arc<SignalHub>) {
    let (app, hub) = app_over(fallback_config(), bar_and_clock());
    let known = ["DP-1", "DP-2", "DP-3"].map(MonitorId::new);
    let scaled = known.into_iter().map(|output| (output, Scale::new(1.0)));
    hub.monitor_scales_tx().send(scaled.collect()).unwrap();
    if let Some(name) = focused {
        focus(&hub, name);
    }
    let current = drawer_sites().into_iter().zip(before.map(state));
    hub.bars_tx().send(current.collect()).unwrap();
    (app, hub)
}

/// The visibility of `drawer` on DP-2 and DP-3 after a module's `verb`, aimed at the focused
/// output `focused`, on a drawer that is doing `before` there, with the logs of the command.
fn aimed_at_focus(
    verb: BarVerbForScript,
    before: [Visibility; 2],
    focused: Option<&str>,
) -> ([Visibility; 2], String) {
    let mut after = before;
    let logs = capture_logs(|| {
        after = cranky_test_utils::block_on(async {
            let (mut app, hub) = app_aiming_at(before, focused);
            let request = UiCommand::Bar {
                command: bar_command(verb, "drawer", None),
                origin: ModuleId::new(7),
            };
            app.run_display_commands(vec![request], &mut RecordingDisplay::new());
            app.advance_holds(&mut RecordingDisplay::new());
            let states = hub.bars_rx().borrow().clone();
            assert!(!states.contains_key(&site("drawer", "DP-1")));
            drawer_sites().map(|placed| states[&placed].visibility())
        });
    });
    (after, logs)
}

/// The lines of `logs` that report a fallback.
fn fallbacks(logs: &str) -> Vec<&str> {
    let reported = |line: &&str| line.contains("acts on every output of the bar");
    logs.lines().filter(reported).collect()
}

/// Every verb over mixed and uniform states, with the states it must leave on the whole bar.
fn assert_falls_back(focused: Option<&str>, reason: &str) {
    use BarVerbForScript::{Hide, Show, Toggle};
    use Visibility::{Hidden, Shown};
    let cases = [
        (Show, [Shown, Hidden], [Shown, Shown]),
        (Hide, [Shown, Hidden], [Hidden, Hidden]),
        (Toggle, [Shown, Hidden], [Shown, Shown]),
        (Toggle, [Shown, Shown], [Hidden, Hidden]),
    ];

    for (verb, before, expected) in cases {
        let (after, logs) = aimed_at_focus(verb, before, focused);

        assert_eq!(after, expected, "{verb:?} from {before:?}");
        let lines = fallbacks(&logs);
        assert_eq!(lines.len(), 1, "one line per command: {logs}");
        let line = lines.concat();
        assert!(line.contains("DEBUG"), "{line}");
        assert!(line.contains("drawer") && line.contains(reason), "{line}");
    }
}

#[test]
fn test_a_focused_command_with_no_focused_output_acts_on_every_output_of_the_bar() {
    assert_falls_back(None, "no output is known to be focused");
}

#[test]
fn test_a_focused_command_on_a_bar_not_on_the_focused_output_acts_on_every_output_of_it() {
    assert_falls_back(Some("DP-1"), "the bar is not on the focused output");
}

#[test]
fn test_a_focused_output_the_bar_is_on_takes_the_command_alone_and_logs_nothing() {
    use Visibility::{Hidden, Shown};

    let (after, logs) = aimed_at_focus(BarVerbForScript::Toggle, [Hidden, Hidden], Some("DP-3"));

    assert_eq!(after, [Hidden, Shown]);
    assert!(fallbacks(&logs).is_empty(), "{logs}");
}

#[test]
fn test_a_focused_command_on_an_unknown_bar_is_an_error_even_with_no_focused_output() {
    let mut errors = HashMap::new();
    let logs = capture_logs(|| {
        errors = run_module_command(bar_command(BarVerbForScript::Show, "gone", None), None).1;
    });

    let origin = ModuleSite::new(None, super::fixtures::key("clock"));
    assert_eq!(
        errors.get(&origin).map(String::as_str),
        Some("no bar called \"gone\" is configured")
    );
    assert!(fallbacks(&logs).is_empty(), "{logs}");
}

#[test]
fn test_a_focused_command_on_a_bar_placed_on_no_output_is_silent() {
    let logs = capture_logs(|| {
        cranky_test_utils::block_on(async {
            let (mut app, hub) = app_over(fallback_config(), bar_and_clock());
            hub.monitor_scales_tx().send(scales()).unwrap();
            app.reconcile_bar_states();
            app.advance_holds(&mut RecordingDisplay::new());
            let before = hub.bars_rx().borrow().clone();
            let request = UiCommand::Bar {
                command: bar_command(BarVerbForScript::Toggle, "nowhere", None),
                origin: ModuleId::new(7),
            };

            app.run_display_commands(vec![request], &mut RecordingDisplay::new());
            app.advance_holds(&mut RecordingDisplay::new());

            assert_eq!(*hub.bars_rx().borrow(), before);
            assert!(hub.module_errors_rx().borrow().is_empty());
        });
    });

    assert!(fallbacks(&logs).is_empty(), "{logs}");
}
