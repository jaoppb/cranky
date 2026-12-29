//! The content variants of a bar follow the outputs: started with the first output that runs
//! one, stopped with the last, tried again after a configuration reload only.

use super::fakes::{CallLog, RecordingDisplay};
use super::fixtures::{Harness, drain, errors_in, harness};
use crate::app::test_fakes::{FakeRegistry, VariantKey};
use cranky_config::adapters::dto::ConfigDto;
use cranky_config::domain::Config;
use cranky_config::domain::Visibility;
use cranky_config::ports::FontValidatorPort;
use cranky_control::domain::{BarSelector, BarVerb, ControlCommand, ControlRequest};
use cranky_events::signals::{BarSite, BarStatesMap};
use cranky_primitives::geometry::{Scale, Size};
use cranky_primitives::{BarName, ContentVariant, ModuleId, MonitorId};
use cranky_test_utils::capture_logs;
use std::collections::HashMap;

struct AnyFont;

impl FontValidatorPort for AnyFont {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

/// The bar `main`, whose rule gives `DP-1` content of its own.
fn config() -> Config {
    let toml =
        "[bar.main]\n[[bar.main.rule]]\nmonitors = [\"DP-1\"]\noptions = { left = [\"clock\"] }\n";
    toml::from_str::<ConfigDto>(toml)
        .unwrap()
        .into_domain(&AnyFont)
        .unwrap()
}

fn plain() -> VariantKey {
    (BarName::main(), ContentVariant::none())
}

fn ruled() -> VariantKey {
    (BarName::main(), ContentVariant::new(vec![0]))
}

/// A registry that can load both variants of `main`: ids 10 and 11 for the plain one, 20 and
/// 21 for the one of the rule.
fn registry() -> FakeRegistry {
    let mut registry = FakeRegistry::default();
    registry.variant_modules = HashMap::from([
        (plain(), vec![ModuleId::new(10), ModuleId::new(11)]),
        (ruled(), vec![ModuleId::new(20), ModuleId::new(21)]),
    ]);
    registry
}

/// The outputs `names` as Wayland reports them.
fn plug(harness: &Harness, names: &[&str]) {
    let scales = names
        .iter()
        .map(|name| (MonitorId::new(*name), Scale::new(1.0)))
        .collect();
    harness.hub.monitor_scales_tx().send(scales).unwrap();
}

/// Reports `names` as the live outputs and lets the app handle it.
async fn replug(harness: &mut Harness, names: &[&str]) {
    plug(harness, names);
    harness
        .app
        .handle_outputs_changed(&mut RecordingDisplay::new())
        .await;
}

fn sender_ids(harness: &Harness) -> Vec<u32> {
    let mut ids: Vec<u32> = harness
        .app
        .layout_senders
        .keys()
        .map(|id| id.value())
        .collect();
    ids.sort_unstable();
    ids
}

#[test]
fn an_output_starts_the_variant_its_name_matches_and_a_second_one_joins_it() {
    cranky_test_utils::block_on(async {
        let registry = registry();
        let calls = registry.calls.clone();
        let mut app = harness(config(), registry);
        drain(&calls);

        replug(&mut app, &["DP-1", "DP-2"]).await;
        assert_eq!(
            drain(&calls),
            ["spawn_variant main", "spawn_variant main[1]"]
        );
        assert_eq!(sender_ids(&app), [10, 11, 20, 21]);

        replug(&mut app, &["DP-1", "DP-2", "DP-3"]).await;
        assert!(drain(&calls).is_empty(), "DP-3 runs the variant DP-2 runs");
        let roots = app.app.read_model.root_modules();
        assert_eq!(roots[&plain()], ModuleId::new(10));
        assert_eq!(roots[&ruled()], ModuleId::new(20));
    });
}

/// An app whose two outputs run both variants, with a size reported by the root of the one of
/// `DP-1`, and the log of what it asked of its registry, emptied.
async fn app_on_both_variants() -> (Harness, CallLog) {
    let registry = registry();
    let calls = registry.calls.clone();
    let mut app = harness(config(), registry);
    replug(&mut app, &["DP-1", "DP-2"]).await;
    let sizes = app.app.read_model.module_sizes_mut();
    let on_dp1 = sizes.entry(MonitorId::new("DP-1")).or_default();
    on_dp1.insert(ModuleId::new(20), Size::new(5, 5));
    drain(&calls);
    (app, calls)
}

#[test]
fn the_last_output_of_a_variant_takes_its_modules_with_it() {
    cranky_test_utils::block_on(async {
        let (mut app, calls) = app_on_both_variants().await;

        replug(&mut app, &["DP-2"]).await;

        assert_eq!(drain(&calls), ["drop_variant main[1]"]);
        assert_eq!(sender_ids(&app), [10, 11]);
        assert!(!app.app.read_model.root_modules().contains_key(&ruled()));
        let sizes = app.app.read_model.module_sizes();
        assert!(
            sizes
                .values()
                .all(|sizes| !sizes.contains_key(&ModuleId::new(20)))
        );
    });
}

#[test]
fn a_replug_starts_a_dropped_variant_again() {
    cranky_test_utils::block_on(async {
        let (mut app, calls) = app_on_both_variants().await;
        replug(&mut app, &["DP-2"]).await;
        drain(&calls);

        replug(&mut app, &["DP-1", "DP-2"]).await;

        assert_eq!(drain(&calls), ["spawn_variant main[1]"]);
        assert_eq!(sender_ids(&app), [10, 11, 20, 21]);
    });
}

/// An app whose registry cannot load the variant of the rule, and the log of its calls, emptied.
fn app_with_a_broken_variant() -> (Harness, CallLog) {
    let mut broken = registry();
    broken.variant_modules.remove(&ruled());
    let calls = broken.calls.clone();
    let app = harness(config(), broken);
    drain(&calls);
    (app, calls)
}

#[test]
fn a_variant_that_fails_is_logged_once_and_not_tried_on_the_next_output_change() {
    let logs = capture_logs(|| {
        cranky_test_utils::block_on(async {
            let (mut app, calls) = app_with_a_broken_variant();

            replug(&mut app, &["DP-1"]).await;
            replug(&mut app, &["DP-1", "DP-2"]).await;

            let asked = drain(&calls);
            assert_eq!(asked, ["spawn_variant main[1]", "spawn_variant main"]);
            assert!(!app.app.read_model.root_modules().contains_key(&ruled()));
        });
    });
    let errors = errors_in(&logs);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("DP-1"), "{}", errors[0]);
}

#[test]
fn a_failed_variant_is_tried_again_after_a_configuration_reload() {
    let logs = capture_logs(|| {
        cranky_test_utils::block_on(async {
            let (mut app, calls) = app_with_a_broken_variant();
            replug(&mut app, &["DP-1"]).await;
            drain(&calls);

            app.app.handle_config_changed(config());

            let asked = drain(&calls);
            assert_eq!(
                asked,
                ["clear", "load", "spawn_all", "spawn_variant main[1]"]
            );
        });
    });
    assert_eq!(
        errors_in(&logs).len(),
        2,
        "once before the reload, once after"
    );
}

#[test]
fn a_bar_without_content_rules_is_never_torn_down() {
    cranky_test_utils::block_on(async {
        let mut app = harness(Config::default(), registry());

        replug(&mut app, &["DP-1"]).await;
        replug(&mut app, &[]).await;

        let calls = drain(&app.app.registry.calls);
        assert!(
            calls.iter().all(|call| !call.contains("variant")),
            "{calls:?}"
        );
    });
}

/// What the bar `main` shows on each output now, as the hub holds it.
fn shown_on(harness: &Harness) -> Vec<(String, Visibility)> {
    let states: BarStatesMap = harness.hub.bars_rx().borrow().clone();
    let mut shown: Vec<(String, Visibility)> = states
        .iter()
        .map(|(site, state): (&BarSite, _)| (site.output().to_string(), state.visibility()))
        .collect();
    shown.sort_by(|left, right| left.0.cmp(&right.0));
    shown
}

fn toggle_main(harness: &mut Harness) {
    let (reply_tx, _reply_rx) = tokio::sync::oneshot::channel();
    let selector = BarSelector::new(vec!["main".to_owned()], Vec::new());
    let command = ControlCommand::Bar(BarVerb::Toggle, selector);
    let request = ControlRequest::new(command, reply_tx);
    harness
        .app
        .handle_control_request(request, &mut RecordingDisplay::new());
    release_at_once(harness);
}

/// Ends every held show as its time limit would: the fake modules never answer.
fn release_at_once(harness: &mut Harness) {
    let second = std::time::Duration::from_secs(1);
    let late = std::time::Instant::now().checked_add(second).unwrap();
    harness.app.holds.set_clock(move || late);
    harness.app.advance_holds(&mut RecordingDisplay::new());
    harness.app.holds.set_clock(std::time::Instant::now);
}

#[test]
fn one_toggle_hides_and_shows_the_bar_on_the_outputs_of_every_variant() {
    cranky_test_utils::block_on(async {
        let mut app = harness(config(), registry());
        replug(&mut app, &["DP-1", "DP-2"]).await;
        app.app.reconcile_bar_states();
        release_at_once(&mut app);
        let roots = app.app.read_model.root_modules().len();
        assert_eq!(roots, 2, "one root per variant");
        let both = |visibility| {
            [
                ("DP-1".to_owned(), visibility),
                ("DP-2".to_owned(), visibility),
            ]
        };
        assert_eq!(shown_on(&app), both(Visibility::Shown));

        toggle_main(&mut app);
        assert_eq!(shown_on(&app), both(Visibility::Hidden));

        toggle_main(&mut app);
        assert_eq!(shown_on(&app), both(Visibility::Shown));
    });
}
