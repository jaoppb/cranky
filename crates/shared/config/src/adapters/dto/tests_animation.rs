//! Tests that the animation tables resolve in order (`[animation]`, the bar's table, a rule) and
//! that every value `cranky config check` refuses is an error.
use std::time::Duration;

use super::*;
use crate::domain::{
    AnimationConfig, AnimationError, AnimationKind, BarConfigError, BarName, Easing,
};
use cranky_primitives::{ModuleOptions, MonitorFocus};

struct AnyFamily;

impl crate::ports::FontValidatorPort for AnyFamily {
    fn is_valid_family(&self, _family: &str) -> bool {
        true
    }
}

fn document(toml_str: &str) -> ConfigDto {
    toml::from_str(toml_str).unwrap_or_else(|error| panic!("{error}"))
}

fn load(toml_str: &str) -> Result<crate::domain::Config, Vec<BarConfigError>> {
    document(toml_str).into_domain(&AnyFamily)
}

fn resolved(toml_str: &str, name: &str) -> AnimationConfig {
    let config = load(toml_str).unwrap_or_else(|errors| panic!("{errors:?}"));
    let name = BarName::new(name).unwrap_or_else(|error| panic!("{error}"));
    let bar = config.bars().get(&name).unwrap_or_else(|| panic!("no bar"));
    bar.resolved_animation()
        .unwrap_or_else(|error| panic!("{error}"))
}

#[test]
fn nothing_moves_unless_asked() {
    let animation = resolved("[bar.main]\n", "main");

    assert!(!animation.is_animated());
}

#[test]
fn the_tables_resolve_in_order_key_by_key() {
    let toml = r#"
        [animation]
        kind = "slide"
        duration_ms = 300
        easing = "linear"

        [bar.main.animation]
        duration_ms = 100

        [bar.other]
    "#;

    let main = resolved(toml, "main");
    let other = resolved(toml, "other");

    assert!(main.is_animated());
    assert_eq!(main.duration(), Duration::from_millis(100));
    assert_eq!(main.easing(), Easing::Linear);
    assert_eq!(other.duration(), Duration::from_millis(300));
}

#[test]
fn a_matching_rule_wins_over_the_bar_table() {
    let toml = r#"
        [bar.main.animation]
        kind = "slide"
        duration_ms = 100

        [[bar.main.rule]]
        focused = true
        animation = { duration_ms = 250 }
    "#;
    let config = load(toml).unwrap();
    let bar = config.bars().running();

    let focused = bar.resolve("DP-1", MonitorFocus::Focused);
    let unfocused = bar.resolve("DP-1", MonitorFocus::Unfocused);

    assert_eq!(
        focused.bar().resolved_animation().unwrap().duration(),
        Duration::from_millis(250)
    );
    assert_eq!(
        unfocused.bar().resolved_animation().unwrap().duration(),
        Duration::from_millis(100)
    );
}

#[test]
fn a_zero_duration_behaves_as_none() {
    let toml = "[animation]\nkind = \"slide\"\nduration_ms = 0\n";

    assert!(!resolved(toml, "main").is_animated());
}

#[test]
fn fade_and_slide_fade_are_kinds() {
    let cases = [
        ("slide", AnimationKind::Slide, true, false),
        ("fade", AnimationKind::Fade, false, true),
        ("slide_fade", AnimationKind::SlideFade, true, true),
        ("none", AnimationKind::None, false, false),
    ];

    for (written, kind, slides, fades) in cases {
        let toml = format!("[animation]\nkind = \"{written}\"\n\n[bar.main]\n");
        let animation = resolved(&toml, "main");

        assert_eq!(animation.kind(), kind, "{written}");
        assert_eq!(animation.is_animated(), kind != AnimationKind::None);
        assert_eq!(kind.slides(), slides, "{written}");
        assert_eq!(kind.fades(), fades, "{written}");
    }
}

#[test]
fn a_zero_duration_fade_behaves_as_none() {
    let toml = "[animation]\nkind = \"fade\"\nduration_ms = 0\n\n[bar.main]\n";

    assert!(!resolved(toml, "main").is_animated());
}

#[test]
fn a_rule_changes_the_kind_of_the_bar_table() {
    let toml = r#"
        [bar.main.animation]
        kind = "slide"

        [[bar.main.rule]]
        focused = true
        animation = { kind = "fade" }
    "#;
    let config = load(toml).unwrap();
    let bar = config.bars().running();

    let focused = bar.resolve("DP-1", MonitorFocus::Focused);
    let unfocused = bar.resolve("DP-1", MonitorFocus::Unfocused);

    assert_eq!(
        focused.bar().resolved_animation().unwrap().kind(),
        AnimationKind::Fade
    );
    assert_eq!(
        unfocused.bar().resolved_animation().unwrap().kind(),
        AnimationKind::Slide
    );
}

fn only_error(toml_str: &str) -> BarConfigError {
    let mut errors = load(toml_str).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    errors.remove(0)
}

#[test]
fn an_unknown_kind_is_an_error() {
    let error = only_error("[bar.main.animation]\nkind = \"spin\"\n");

    let text = error.to_string();
    assert!(
        text.contains("\"fade\"") && text.contains("\"slide_fade\""),
        "{text}"
    );

    assert!(matches!(
        error,
        BarConfigError::InvalidAnimation {
            error: AnimationError::UnknownKind { .. },
            ..
        }
    ));
}

#[test]
fn an_unknown_easing_is_an_error() {
    let error = only_error("[bar.main.animation]\neasing = \"bounce\"\n");

    assert!(matches!(
        error,
        BarConfigError::InvalidAnimation {
            error: AnimationError::UnknownEasing { .. },
            ..
        }
    ));
}

#[test]
fn a_duration_outside_zero_to_5000_is_an_error() {
    for bad in ["5001", "-1", "1.5"] {
        let error = only_error(&format!("[bar.main.animation]\nduration_ms = {bad}\n"));

        assert!(
            matches!(
                error,
                BarConfigError::InvalidAnimation {
                    error: AnimationError::DurationOutOfRange { .. },
                    ..
                }
            ),
            "{bad}"
        );
    }
}

#[test]
fn a_bezier_with_x_outside_zero_to_one_is_an_error() {
    let error = only_error("[bar.main.animation]\neasing = \"cubic_bezier(2, 0, 0.5, 1)\"\n");

    assert!(matches!(
        error,
        BarConfigError::InvalidAnimation {
            error: AnimationError::BezierOutOfRange { .. },
            ..
        }
    ));
}

#[test]
fn a_bad_root_table_is_reported_by_itself() {
    let error = only_error("[animation]\nkind = \"spin\"\n");

    assert!(matches!(error, BarConfigError::InvalidRootAnimation(_)));
}

#[test]
fn a_bad_value_in_a_rule_is_an_error() {
    let toml = r"
        [bar.main]
        [[bar.main.rule]]
        focused = true
        animation = { duration_ms = 9000 }
    ";

    let errors = load(toml).unwrap_err();

    assert!(matches!(errors[0], BarConfigError::RuleInvalidAlone { .. }));
    assert!(matches!(
        errors[1],
        BarConfigError::RuleInvalidMerged { .. }
    ));
}

#[test]
fn an_unknown_key_is_an_error() {
    let options = ModuleOptions::default();
    assert!(AnimationConfig::from_options(&options).is_ok());

    let error = only_error("[bar.main.animation]\nspeed = 3\n");

    assert!(matches!(
        error,
        BarConfigError::InvalidAnimation {
            error: AnimationError::UnknownKey { .. },
            ..
        }
    ));
}
