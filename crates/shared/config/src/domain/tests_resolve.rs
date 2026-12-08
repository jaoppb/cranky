//! Tests that a bar resolves for an output and a focus state by merging the matching rules over
//! it in file order, and that a rule which would break a cross-key rule is skipped.
use cranky_primitives::{MonitorFocus, PopupOffset};

use super::*;

fn patterns(list: &[&str]) -> Option<MonitorPatterns> {
    MonitorPatterns::new(list.iter().map(|pattern| (*pattern).to_string()).collect())
}

fn rule(monitors: &[&str], focused: Option<MonitorFocus>, overrides: BarOverrides) -> BarRule {
    let monitors = if monitors.is_empty() {
        None
    } else {
        patterns(monitors)
    };
    BarRule::new(monitors, focused, overrides).expect("a rule with a condition")
}

fn bar_with(rules: Vec<BarRule>) -> BarConfig {
    BarConfig::default()
        .with_size(BarSize::Pixels(40))
        .with_rules(rules)
}

#[test]
fn test_a_rule_with_no_condition_is_refused() {
    assert!(BarRule::new(None, None, BarOverrides::default()).is_none());
}

#[test]
fn test_a_rule_matches_only_when_every_condition_it_states_holds() {
    let both = rule(
        &["eDP-1"],
        Some(MonitorFocus::Unfocused),
        BarOverrides::default(),
    );

    assert!(both.matches("eDP-1", MonitorFocus::Unfocused));
    assert!(!both.matches("eDP-1", MonitorFocus::Focused));
    assert!(!both.matches("DP-2", MonitorFocus::Unfocused));
    let monitor_only = rule(&["!eDP-1"], None, BarOverrides::default());
    assert!(monitor_only.matches("DP-2", MonitorFocus::Focused));
    assert!(monitor_only.matches("DP-2", MonitorFocus::Unfocused));
    assert!(!monitor_only.matches("eDP-1", MonitorFocus::Focused));
}

#[test]
fn test_with_no_matching_rule_the_bar_is_the_base() {
    let bar = bar_with(vec![rule(
        &["eDP-1"],
        None,
        BarOverrides::default().with_size(BarSize::Pixels(20)),
    )]);

    let resolved = bar.resolve("DP-2", MonitorFocus::Focused);

    assert_eq!(resolved.bar().size(), BarSize::Pixels(40));
    assert_eq!(resolved.applied(), Vec::<usize>::new());
}

/// A bar 40 thick with the three rules of the issue's example, written in this order.
fn example_bar() -> BarConfig {
    let unfocused = BarOverrides::default().with_size(BarSize::Pixels(34));
    let laptop = BarOverrides::default()
        .with_size(BarSize::Pixels(30))
        .with_edge(Edge::Bottom);
    let laptop_unfocused = BarOverrides::default().with_size(BarSize::Pixels(26));
    bar_with(vec![
        rule(&[], Some(MonitorFocus::Unfocused), unfocused),
        rule(&["eDP-1"], None, laptop),
        rule(&["eDP-1"], Some(MonitorFocus::Unfocused), laptop_unfocused),
    ])
}

#[test]
fn test_a_later_matching_rule_wins_over_an_earlier_one_and_the_base() {
    let bar = example_bar();

    let unfocused = bar.resolve("eDP-1", MonitorFocus::Unfocused);
    assert_eq!(unfocused.bar().size(), BarSize::Pixels(26));
    assert_eq!(unfocused.bar().edge(), Edge::Bottom);
    assert_eq!(unfocused.applied(), [0, 1, 2]);

    let focused = bar.resolve("eDP-1", MonitorFocus::Focused);
    assert_eq!(focused.bar().size(), BarSize::Pixels(30));
    assert_eq!(focused.applied(), [1]);
}

#[test]
fn test_a_rule_that_does_not_match_leaves_the_bar_as_the_base_has_it() {
    let other = example_bar().resolve("DP-2", MonitorFocus::Unfocused);

    assert_eq!(other.bar().size(), BarSize::Pixels(34));
    assert_eq!(other.bar().edge(), Edge::Top);
}

/// A rule on `eDP-1` making the bar 20 thick, and one on focus making it 50.
fn narrow_and_broad() -> (BarRule, BarRule) {
    let narrow = BarOverrides::default().with_size(BarSize::Pixels(20));
    let broad = BarOverrides::default().with_size(BarSize::Pixels(50));
    (
        rule(&["eDP-1"], None, narrow),
        rule(&[], Some(MonitorFocus::Focused), broad),
    )
}

#[test]
fn test_the_order_of_the_rules_decides_not_their_specificity() {
    let (narrow, broad) = narrow_and_broad();
    let narrow_last = bar_with(vec![broad.clone(), narrow.clone()]);
    let broad_last = bar_with(vec![narrow, broad]);

    let size_of = |bar: &BarConfig| bar.resolve("eDP-1", MonitorFocus::Focused).bar().size();

    assert_eq!(size_of(&narrow_last), BarSize::Pixels(20));
    assert_eq!(size_of(&broad_last), BarSize::Pixels(50));
}

/// A bar whose margin is 1/2/3/4, with two rules that set its top margin, a popup key and the
/// `dismiss` list, and a second popup key.
fn merging_bar() -> BarConfig {
    let partial = PartialMarginConfig::new(
        AxisMargins::new(Some(MarginOffset::new(7)), None),
        AxisMargins::new(None, None),
    );
    let first = BarOverrides::default()
        .with_margin(partial)
        .with_popup(PopupOverride::new(None, Some(PopupEmbed::Subsurface)))
        .with_dismiss(vec![DismissTrigger::Escape]);
    let second =
        BarOverrides::default().with_popup(PopupOverride::new(Some(PopupOffset::new(0, 4)), None));
    let margin = MarginConfig::new(
        AxisMargins::new(MarginOffset::new(1), MarginOffset::new(2)),
        AxisMargins::new(MarginOffset::new(3), MarginOffset::new(4)),
    );
    bar_with(vec![
        rule(&[], Some(MonitorFocus::Focused), first),
        rule(&["eDP-1"], None, second),
    ])
    .with_margin(margin)
    .with_keyboard(KeyboardMode::OnDemand)
    .with_dismiss(vec![DismissTrigger::FocusLost])
}

#[test]
fn test_tables_merge_key_by_key_and_scalars_and_lists_replace() {
    let resolved = merging_bar().resolve("eDP-1", MonitorFocus::Focused);
    let margin = resolved.bar().margin();

    assert_eq!(
        [margin.top(), margin.bottom(), margin.left(), margin.right()].map(MarginOffset::value),
        [7, 2, 3, 4]
    );
    let popup = resolved.bar().popup();
    assert_eq!(popup.embed(), Some(PopupEmbed::Subsurface));
    assert_eq!(popup.offset(), Some(PopupOffset::new(0, 4)));
    assert_eq!(resolved.bar().dismiss(), [DismissTrigger::Escape]);
}

/// A bar on a keyboard that needs `escape`, with two rules that are valid alone and invalid
/// together: the first drops `escape` for `focus_lost`, the second asks for an exclusive keyboard.
fn conflicting_bar() -> BarConfig {
    bar_with(vec![
        rule(
            &["eDP-1"],
            None,
            BarOverrides::default()
                .with_keyboard(KeyboardMode::OnDemand)
                .with_dismiss(vec![DismissTrigger::FocusLost]),
        ),
        rule(
            &[],
            Some(MonitorFocus::Focused),
            BarOverrides::default().with_keyboard(KeyboardMode::Exclusive),
        ),
    ])
    .with_keyboard(KeyboardMode::Exclusive)
    .with_dismiss(vec![DismissTrigger::Escape])
}

#[test]
fn test_a_rule_that_would_break_a_cross_key_rule_is_skipped_at_runtime() {
    let bar = conflicting_bar();

    let both = bar.resolve("eDP-1", MonitorFocus::Focused);
    assert_eq!(both.applied(), [0]);
    assert_eq!(both.skipped(), [1]);
    assert_eq!(both.bar().keyboard(), KeyboardMode::OnDemand);

    let second_only = bar.resolve("DP-2", MonitorFocus::Focused);
    assert_eq!(second_only.applied(), [1]);
    assert_eq!(second_only.skipped(), Vec::<usize>::new());
}

#[test]
fn test_rules_valid_alone_but_invalid_together_are_an_error_at_load() {
    let errors = conflicting_bar().validate_rules();

    assert!(
        errors
            .iter()
            .all(|error| matches!(error, BarConfigError::RuleInvalidMerged { .. })),
        "{errors:?}"
    );
    assert_eq!(errors.len(), 2);
}

#[test]
fn test_a_rule_invalid_alone_is_an_error_naming_its_place() {
    let bar = bar_with(vec![rule(
        &["eDP-1"],
        None,
        BarOverrides::default().with_dismiss(vec![DismissTrigger::Escape]),
    )]);

    let errors = bar.validate_rules();

    assert_eq!(
        errors[0],
        BarConfigError::RuleInvalidAlone {
            bar: "main".into(),
            index: 1,
            reason: "bar \"main\": dismiss needs keyboard = \"on_demand\" or \"exclusive\"".into(),
        }
    );
}

#[test]
fn test_rules_are_not_validated_over_a_bar_that_is_itself_invalid() {
    let bar = bar_with(vec![rule(
        &["eDP-1"],
        None,
        BarOverrides::default().with_size(BarSize::Pixels(20)),
    )])
    .with_keyboard(KeyboardMode::Exclusive);

    assert_eq!(bar.validate_rules(), []);
    assert_eq!(bar.validate().len(), 1);
}

#[test]
fn test_a_rules_popup_override_wins_over_the_bars_own_for_the_keys_it_sets_only() {
    let own = PopupOverride::new(Some(PopupOffset::new(0, 20)), Some(PopupEmbed::Composite));
    let rule_popup = PopupOverride::new(Some(PopupOffset::new(0, 2)), None);
    let rules = vec![rule(
        &[],
        Some(MonitorFocus::Focused),
        BarOverrides::default().with_popup(rule_popup),
    )];
    let bar = bar_with(rules).with_popup(own);

    let focused = bar.resolve("eDP-1", MonitorFocus::Focused);
    assert_eq!(focused.bar().popup().offset(), Some(PopupOffset::new(0, 2)));
    assert_eq!(focused.bar().popup().embed(), Some(PopupEmbed::Composite));

    let unfocused = bar.resolve("eDP-1", MonitorFocus::Unfocused);
    assert_eq!(
        unfocused.bar().popup().offset(),
        Some(PopupOffset::new(0, 20))
    );
}
