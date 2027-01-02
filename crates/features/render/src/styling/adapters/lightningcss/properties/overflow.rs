//! `overflow-y`: `scroll`, `auto` and `hidden`. The `overflow` shorthand, `overflow-x` and any
//! other value do nothing, with one warning per distinct declaration.
use super::color_font::css_wide_keyword;
use crate::styling::domain::{ComputedStyle, OverflowY};
use lightningcss::properties::Property;
use lightningcss::properties::overflow::OverflowKeyword;
use lightningcss::stylesheet::PrinterOptions;
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex, PoisonError};

/// The declarations already warned about: a sheet several modules load, and a `var()` resolved
/// on every render, warn once.
static WARNED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

/// Applies an `overflow-y` declaration; returns whether `prop` declares any overflow.
pub(crate) fn apply_overflow(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    match prop {
        Property::OverflowY(keyword) => apply_keyword(style, *keyword, prop),
        Property::Overflow(_) | Property::OverflowX(_) => warn_once(prop),
        Property::Unparsed(unparsed) => match unparsed.property_id.name() {
            "overflow" | "overflow-x" | "overflow-y" => warn_unless_cascaded(prop),
            _ => return false,
        },
        _ => return false,
    }
    true
}

fn apply_keyword(style: &mut ComputedStyle, keyword: OverflowKeyword, prop: &Property<'_>) {
    match keyword {
        OverflowKeyword::Scroll | OverflowKeyword::Auto => style.set_overflow_y(OverflowY::Scroll),
        OverflowKeyword::Hidden => style.set_overflow_y(OverflowY::Hidden),
        OverflowKeyword::Visible | OverflowKeyword::Clip => warn_once(prop),
    }
}

/// Warns about an unparsed declaration that is neither a CSS-wide keyword nor a `var()`, which
/// the cascade resolves and brings back here.
fn warn_unless_cascaded(prop: &Property<'_>) {
    let var = written(prop).contains("var(");
    if !var && css_wide_keyword(prop).is_none() {
        warn_once(prop);
    }
}

/// `prop` as `name: value`.
fn written(prop: &Property<'_>) -> String {
    prop.to_css_string(false, PrinterOptions::default())
        .unwrap_or_default()
}

fn warn_once(prop: &Property<'_>) {
    let declaration = written(prop);
    let mut warned = WARNED.lock().unwrap_or_else(PoisonError::into_inner);
    if warned.insert(declaration.clone()) {
        log_unsupported_overflow(&declaration);
    }
}

/// Warns that `declaration` is not a supported overflow one and is ignored.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unsupported_overflow(declaration: &str) {
    tracing::warn!(
        declaration,
        "only overflow-y: scroll, auto or hidden is supported; ignoring"
    );
}

#[cfg(test)]
mod tests {
    use super::super::parse_property_list;
    use super::*;
    use cranky_test_utils::capture_logs;
    use lightningcss::rules::CssRule;
    use lightningcss::stylesheet::{ParserOptions, StyleSheet};

    fn parsed(declarations: &str) -> ComputedStyle {
        let css = format!("box {{ {declarations} }}");
        let sheet = StyleSheet::parse(&css, ParserOptions::default()).unwrap();
        let CssRule::Style(style_rule) = sheet.rules.0.first().unwrap() else {
            panic!("expected a style rule");
        };
        parse_property_list(&style_rule.declarations.declarations)
    }

    fn logged(declarations: &str) -> (ComputedStyle, String) {
        let mut style = None;
        let logs = capture_logs(|| style = Some(parsed(declarations)));
        (style.unwrap(), logs)
    }

    #[test]
    fn test_scroll_auto_and_hidden_set_the_overflow() {
        let values = ["scroll", "auto", "hidden", "AUTO"]
            .map(|value| parsed(&format!("overflow-y: {value};")).overflow_y());

        assert_eq!(
            values,
            [
                Some(OverflowY::Scroll),
                Some(OverflowY::Scroll),
                Some(OverflowY::Hidden),
                Some(OverflowY::Scroll)
            ]
        );
    }

    #[test]
    fn test_the_shorthand_and_overflow_x_warn_and_change_nothing() {
        for declaration in [
            "overflow: scroll",
            "overflow-x: auto",
            "overflow: hidden auto",
        ] {
            let (style, logs) = logged(&format!("{declaration};"));

            assert_eq!(style, ComputedStyle::default(), "{declaration}");
            assert!(logs.contains("ignoring"), "{declaration}: {logs}");
        }
    }

    #[test]
    fn test_other_values_of_overflow_y_warn_and_change_nothing() {
        for declaration in [
            "overflow-y: visible",
            "overflow-y: clip",
            "overflow-y: paged",
        ] {
            let (style, logs) = logged(&format!("{declaration};"));

            assert_eq!(style, ComputedStyle::default(), "{declaration}");
            assert!(logs.contains("ignoring"), "{declaration}: {logs}");
        }
    }

    #[test]
    fn test_a_rejected_value_leaves_the_earlier_one() {
        let style = parsed("overflow-y: scroll; overflow-y: sideways;");

        assert_eq!(style.overflow_y(), Some(OverflowY::Scroll));
    }

    #[test]
    fn test_one_declaration_warns_once() {
        let first = logged("overflow-x: clip;").1;
        let second = logged("overflow-x: clip;").1;

        assert!(first.contains("ignoring"), "{first}");
        assert!(!second.contains("ignoring"), "{second}");
    }

    #[test]
    fn test_a_var_and_a_css_wide_keyword_do_not_warn() {
        let logs = logged("overflow-y: var(--scrolling); overflow: inherit;").1;

        assert!(!logs.contains("ignoring"), "{logs}");
    }
}
