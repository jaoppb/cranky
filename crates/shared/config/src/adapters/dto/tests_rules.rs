//! Tests that `[[bar.<name>.rule]]` entries parse, refuse what a rule may not hold and reach the
//! domain bar in file order, and that `[root.unfocused]` becomes one rule.
use cranky_primitives::MonitorFocus;

use super::*;
use crate::domain::{BarConfigError, BarSize, Edge, MarginOffset};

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
    for key in [
        "visible = false",
        "module = \"x\"",
        "options = {}",
        "modules = {}",
    ] {
        let toml_str = format!("[bar.main]\n[[bar.main.rule]]\nfocused = true\n{key}\n");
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
fn test_root_unfocused_becomes_one_unfocused_rule() {
    let config =
        load("[root]\nheight = 42\n[root.unfocused]\nheight = 24\nmargin = { top = 5 }\n").unwrap();

    let bar = config.bars().running();
    assert_eq!(bar.rules().len(), 1);
    assert_eq!(bar.rules()[0].focused(), Some(MonitorFocus::Unfocused));
    let focused = bar.resolve("DP-1", MonitorFocus::Focused);
    assert_eq!(focused.bar().size(), BarSize::Pixels(42));
    let unfocused = bar.resolve("DP-1", MonitorFocus::Unfocused);
    assert_eq!(unfocused.bar().size(), BarSize::Pixels(24));
    assert_eq!(unfocused.bar().margin().top(), MarginOffset::new(5));
}

#[test]
fn test_a_root_without_unfocused_has_no_rule() {
    let config = load("[root]\nheight = 42\n").unwrap();

    assert_eq!(config.bars().running().rules(), []);
}
