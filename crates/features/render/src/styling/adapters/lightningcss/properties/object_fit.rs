//! `object-fit`, which lightningcss does not type: it arrives as an unknown custom property.
use crate::styling::domain::{ComputedStyle, ObjectFit};
use lightningcss::properties::Property;
use lightningcss::properties::custom::CustomPropertyName;
use lightningcss::stylesheet::PrinterOptions;

const NAME: &str = "object-fit";

/// Applies an `object-fit` declaration; returns whether `prop` was one.
///
/// An unknown value leaves the fit unset (so `fill`) and is logged at warn.
pub(crate) fn apply_object_fit(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    let Property::Custom(custom) = prop else {
        return false;
    };
    let CustomPropertyName::Unknown(name) = &custom.name else {
        return false;
    };
    if !name.as_ref().eq_ignore_ascii_case(NAME) {
        return false;
    }
    let Ok(full) = prop.to_css_string(false, PrinterOptions::default()) else {
        return true;
    };
    let value = full.split_once(':').map_or("", |(_, raw_value)| raw_value);
    match ObjectFit::from_keyword(value) {
        Some(fit) => style.set_object_fit(fit),
        None => log_unknown_object_fit(value.trim()),
    }
    true
}

/// Warns that `value` is not an `object-fit` keyword and is ignored.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unknown_object_fit(value: &str) {
    tracing::warn!(value, "unknown object-fit value; ignoring");
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::capture_logs;
    use lightningcss::rules::CssRule;
    use lightningcss::stylesheet::{ParserOptions, StyleSheet};

    fn declarations(css: &str) -> Vec<Property<'_>> {
        let sheet = StyleSheet::parse(css, ParserOptions::default()).unwrap();
        let CssRule::Style(style_rule) = sheet.rules.0.first().unwrap() else {
            panic!("expected a style rule");
        };
        style_rule.declarations.declarations.clone()
    }

    fn applied(value: &str) -> (ComputedStyle, Vec<bool>) {
        let css = format!("image {{ object-fit: {value}; }}");
        let mut style = ComputedStyle::default();
        let handled = declarations(&css)
            .iter()
            .map(|prop| apply_object_fit(&mut style, prop))
            .collect();
        (style, handled)
    }

    #[test]
    fn test_each_keyword_sets_the_fit() {
        let fits = ["fill", "contain", "cover", "none", "scale-down"]
            .map(|keyword| applied(keyword).0.object_fit());
        assert_eq!(
            fits,
            [
                Some(ObjectFit::Fill),
                Some(ObjectFit::Contain),
                Some(ObjectFit::Cover),
                Some(ObjectFit::None),
                Some(ObjectFit::ScaleDown)
            ]
        );
    }

    #[test]
    fn test_the_declaration_is_claimed() {
        assert_eq!(applied("cover").1, [true]);
    }

    #[test]
    fn test_an_unknown_value_stays_unset_and_warns() {
        let mut result = None;
        let logs = capture_logs(|| result = Some(applied("stretch")));
        let (style, handled) = result.unwrap();
        assert_eq!(style.object_fit(), None);
        assert_eq!(handled, [true]);
        assert_eq!(logs.matches("unknown object-fit value").count(), 1);
    }

    #[test]
    fn test_another_property_is_not_claimed() {
        let mut style = ComputedStyle::default();
        let props = declarations("image { opacity: 0.5; }");
        let claimed: Vec<bool> = props
            .iter()
            .map(|prop| apply_object_fit(&mut style, prop))
            .collect();
        assert_eq!(claimed, [false]);
        assert_eq!(style.object_fit(), None);
    }
}
