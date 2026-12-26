//! `white-space`, and `line-clamp`, which lightningcss does not type: it arrives as an unknown
//! custom property.
use super::color_font::css_wide_keyword;
use crate::styling::domain::{ComputedStyle, CssWideKeyword, WhiteSpace};
use cranky_canvas::ports::text::LineLimit;
use lightningcss::properties::Property;
use lightningcss::properties::custom::CustomPropertyName;
use lightningcss::properties::text::WhiteSpace as LightningWhiteSpace;
use lightningcss::stylesheet::PrinterOptions;
use std::num::NonZeroUsize;

/// Applies a `white-space` or `line-clamp` declaration; returns whether `prop` was one.
///
/// A value this renderer does not know sets nothing and is logged at warn. The CSS-wide
/// keywords of `white-space` set nothing here: the cascade reads them.
pub(crate) fn apply_wrapping(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    match prop {
        Property::WhiteSpace(value) => apply_white_space(style, *value),
        Property::Unparsed(unparsed) if unparsed.property_id.name() == "white-space" => {
            warn_unless_cascaded(prop);
        }
        Property::Custom(custom) => {
            let CustomPropertyName::Unknown(name) = &custom.name else {
                return false;
            };
            if !name.as_ref().eq_ignore_ascii_case("line-clamp") {
                return false;
            }
            apply_line_clamp(style, prop);
        }
        _ => return false,
    }
    true
}

fn apply_white_space(style: &mut ComputedStyle, value: LightningWhiteSpace) {
    match value {
        LightningWhiteSpace::Pre => style.set_white_space(WhiteSpace::Pre),
        LightningWhiteSpace::PreWrap => style.set_white_space(WhiteSpace::PreWrap),
        _ => log_unknown_value("white-space", &written_of(&Property::WhiteSpace(value))),
    }
}

fn apply_line_clamp(style: &mut ComputedStyle, prop: &Property<'_>) {
    let value = written_of(prop);
    match line_limit(&value) {
        Some(limit) => style.set_line_clamp(limit),
        None if value.contains("var(") => {}
        None => log_unknown_value("line-clamp", &value),
    }
}

/// The limit `value` names: a line count, or `none`, which `initial` and `unset` also give as
/// the property does not inherit.
fn line_limit(value: &str) -> Option<LineLimit> {
    let lifted = ["none", "initial", "unset"]
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(value));
    if lifted {
        return Some(LineLimit::Unlimited);
    }
    value.parse::<NonZeroUsize>().ok().map(LineLimit::Lines)
}

/// Warns about an unparsed `white-space` that is neither a keyword nor a `var()`.
fn warn_unless_cascaded(prop: &Property<'_>) {
    let keyword: Option<CssWideKeyword> = css_wide_keyword(prop);
    let value = written_of(prop);
    if keyword.is_none() && !value.contains("var(") {
        log_unknown_value("white-space", &value);
    }
}

/// The value `prop` is written with.
fn written_of(prop: &Property<'_>) -> String {
    let full = prop
        .to_css_string(false, PrinterOptions::default())
        .unwrap_or_default();
    full.split_once(':')
        .map_or("", |(_, value)| value)
        .trim()
        .to_string()
}

/// Warns that `value` is not one `property` takes and is ignored.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unknown_value(property: &str, value: &str) {
    tracing::warn!(property, value, "unknown value; ignoring");
}
