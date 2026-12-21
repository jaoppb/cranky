//! Tests that `[[bar.<name>.rule]]` entries parse, refuse what a rule may not hold and reach the
//! domain bar in file order, and that `[root.unfocused]` becomes one rule.
use cranky_primitives::MonitorFocus;

use super::*;
use crate::domain::{BarConfigError, BarSize, DismissTrigger, Edge, MarginOffset, PopupEmbed};

struct AnyFamily;

impl crate::ports::FontValidatorPort for AnyFamily {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

fn document(toml_str: &str) -> ConfigDto {
    toml::from_str(toml_str).expect("a valid document")
}

fn load(toml_str: &str) -> Result<crate::domain::Config, Vec<BarConfigError>> {
    document(toml_str).into_domain(&AnyFamily)
}

const RULES: &str = r#"
    [bar.main]
    size = 40

    [[bar.main.rule]]
    focused = false
    size = 34

    [[bar.main.rule]]
    monitors = ["eDP-1"]
    size = 30
    edge = "bottom"

    [[bar.main.rule]]
    monitors = ["eDP-1"]
    focused = false
    size = 26
    margin = { top = 3 }
"#;

#[test]
fn test_rules_reach_the_bar_in_file_order_with_their_conditions() {
    let config = load(RULES).unwrap();

    let rules = config.bars().running().rules();
    assert_eq!(rules.len(), 3);
    assert_eq!(rules[0].focused(), Some(MonitorFocus::Unfocused));
    assert!(rules[0].monitors().is_none());
    assert!(rules[1].monitors().unwrap().accepts("eDP-1"));
    assert_eq!(rules[1].focused(), None);
}

#[test]
fn test_the_example_resolves_per_monitor_and_focus() {
    let config = load(RULES).unwrap();
    let bar = config.bars().running();

    let laptop = bar.resolve("eDP-1", MonitorFocus::Unfocused);
    assert_eq!(laptop.bar().size(), BarSize::Pixels(26));
    assert_eq!(laptop.bar().edge(), Edge::Bottom);
    assert_eq!(laptop.bar().margin().top(), MarginOffset::new(3));

    let desk = bar.resolve("DP-1", MonitorFocus::Unfocused);
    assert_eq!(desk.bar().size(), BarSize::Pixels(34));
    assert_eq!(desk.bar().edge(), Edge::Top);

    let focused = bar.resolve("DP-1", MonitorFocus::Focused);
    assert_eq!(focused.bar().size(), BarSize::Pixels(40));
}

#[test]
fn test_a_rule_without_a_condition_is_an_error() {
    let errors = load("[bar.main]\n[[bar.main.rule]]\nsize = 20\n").unwrap_err();

    assert_eq!(
        errors,
        [BarConfigError::RuleWithoutCondition {
            bar: "main".into(),
            index: 1
        }]
    );
}

#[test]
fn test_a_key_that_is_not_per_monitor_is_refused_with_its_reason() {
    for key in ["visible = false", "module = \"x\""] {
        let toml_str = format!("[bar.main]\n[[bar.main.rule]]\nmonitors = [\"a\"]\n{key}\n");
        let errors = load(&toml_str).unwrap_err();

        let [BarConfigError::RuleKeyNotOverridable { key: refused, .. }] = errors.as_slice() else {
            panic!("{key}: {errors:?}");
        };
        assert!(key.starts_with(refused), "{key}");
        assert!(errors[0].to_string().contains("cannot set"));
    }
}

#[test]
fn test_an_unknown_key_in_a_rule_is_an_error() {
    let error = toml::from_str::<ConfigDto>(
        "[bar.main]\n[[bar.main.rule]]\nfocused = true\nleft = [\"clock\"]\n",
    )
    .unwrap_err();

    assert!(
        error.to_string().contains("unknown field `left`"),
        "{error}"
    );
}

#[test]
fn test_an_empty_monitor_list_in_a_rule_is_an_error() {
    let errors = load("[bar.main]\n[[bar.main.rule]]\nmonitors = []\n").unwrap_err();

    assert_eq!(
        errors,
        [BarConfigError::EmptyMonitors { bar: "main".into() }]
    );
}

#[test]
fn test_a_bad_size_in_a_rule_is_reported_like_one_in_the_bar() {
    let errors = load("[bar.main]\n[[bar.main.rule]]\nfocused = true\nsize = 0\n").unwrap_err();

    assert_eq!(
        errors,
        [BarConfigError::BelowOnePixel {
            bar: "main".into(),
            key: "size"
        }]
    );
}

#[test]
fn test_a_rule_that_breaks_a_cross_key_rule_alone_is_an_error_at_load() {
    let errors = load("[bar.main]\n[[bar.main.rule]]\nfocused = true\nkeyboard = \"exclusive\"\n")
        .unwrap_err();

    assert!(
        matches!(errors[0], BarConfigError::RuleInvalidAlone { index: 1, .. }),
        "{errors:?}"
    );
}

#[test]
fn test_a_rule_can_set_dismiss_to_click_outside() {
    let config = load(
        "[bar.main]\nkeyboard = \"on_demand\"\ndismiss = [\"escape\"]\n\
         [[bar.main.rule]]\nfocused = true\ndismiss = [\"click_outside\"]\n",
    )
    .unwrap();
    let bar = config.bars().running();

    let focused = bar.resolve("DP-1", MonitorFocus::Focused);
    assert_eq!(focused.bar().dismiss(), [DismissTrigger::ClickOutside]);
    let other = bar.resolve("DP-1", MonitorFocus::Unfocused);
    assert_eq!(other.bar().dismiss(), [DismissTrigger::Escape]);
}

fn refusal_reason(toml_str: &str) -> &'static str {
    let errors = load(toml_str).unwrap_err();
    let [BarConfigError::RuleKeyNotOverridable { reason, .. }] = errors.as_slice() else {
        panic!("{errors:?}");
    };
    reason
}

#[test]
fn test_content_in_a_rule_that_states_focused_is_refused_with_the_focus_reason() {
    for condition in ["focused = true", "monitors = [\"a\"]\nfocused = false"] {
        for key in ["options = { a = 1 }", "modules = { clock = { a = 1 } }"] {
            let toml_str = format!("[bar.main]\n[[bar.main.rule]]\n{condition}\n{key}\n");
            assert!(refusal_reason(&toml_str).contains("every focus move"));
        }
    }
}

#[test]
fn test_content_in_a_rule_with_monitors_parses_into_its_overrides() {
    let config = load(
        "[bar.main]\n[[bar.main.rule]]\nmonitors = [\"DP-1\"]\noptions = { left = [\"a\"] }\n\
         modules = { clock = { format = \"x\" } }\n",
    )
    .unwrap();

    let rule = &config.bars().running().rules()[0];
    assert!(rule.is_content());
    let bar = rule
        .overrides()
        .apply_content(config.bars().running().clone());
    assert!(bar.options().get("left").is_some());
    assert!(bar.module_options("clock").unwrap().get("format").is_some());
}

#[test]
fn test_paint_in_a_rule_that_states_focused_is_refused_with_its_reason() {
    for condition in ["focused = true", "monitors = [\"a\"]\nfocused = false"] {
        let toml_str =
            format!("[bar.main]\n[[bar.main.rule]]\n{condition}\npaint = \"subsurface\"\n");
        assert!(refusal_reason(&toml_str).contains("rebuilt on every focus move"));
    }
}

#[test]
fn test_paint_in_a_rule_with_monitors_overrides_the_bar_on_a_matching_output_only() {
    let config =
        load("[bar.main]\n[[bar.main.rule]]\nmonitors = [\"DP-1\"]\npaint = \"subsurface\"\n")
            .unwrap();

    let bar = config.bars().running();
    let matching = bar.resolve("DP-1", MonitorFocus::Focused);
    let other = bar.resolve("DP-2", MonitorFocus::Focused);
    assert_eq!(matching.bar().paint(), PopupEmbed::Subsurface);
    assert_eq!(other.bar().paint(), PopupEmbed::Composite);
}

#[test]
fn test_a_later_rule_paint_wins_over_an_earlier_one() {
    let config = load(
        "[bar.main]\n[[bar.main.rule]]\nmonitors = [\"DP-1\"]\npaint = \"subsurface\"\n\
         [[bar.main.rule]]\nmonitors = [\"DP-1\"]\npaint = \"composite\"\n",
    )
    .unwrap();

    let resolved = config
        .bars()
        .running()
        .resolve("DP-1", MonitorFocus::Focused);
    assert_eq!(resolved.bar().paint(), PopupEmbed::Composite);
}
