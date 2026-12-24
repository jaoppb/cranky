//! `cursor`: the CSS keywords. `url()` images and unknown words are dropped, with one warning
//! per distinct value.
use crate::styling::domain::{ComputedStyle, CssWideKeyword};
use cranky_primitives::cursor::CursorShape;
use lightningcss::properties::Property;
use lightningcss::stylesheet::PrinterOptions;
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex, PoisonError};

/// The values already warned about: a sheet several modules load, and a `var()` resolved on
/// every render, warn once.
static WARNED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

/// Applies a `cursor` declaration; returns whether `prop` was one.
///
/// `auto` and the CSS-wide keywords set nothing here: the cascade reads them as keywords. An
/// unsupported value sets nothing either, so an earlier declaration applies.
pub(crate) fn apply_cursor(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    let Some(value) = declared_value(prop) else {
        return false;
    };
    if let Some(shape) = CursorShape::from_keyword(&value) {
        style.set_cursor(shape);
    } else if !is_keyword(&value) {
        warn_once(&value);
    }
    true
}

/// `cursor: auto` as the CSS-wide `initial`, which it is equal to.
pub(super) fn auto_keyword(prop: &Property<'_>) -> Option<CssWideKeyword> {
    declared_value(prop)?
        .eq_ignore_ascii_case("auto")
        .then_some(CssWideKeyword::Initial)
}

/// The written value of `prop` when it declares `cursor`, without `var()`.
fn declared_value(prop: &Property<'_>) -> Option<String> {
    let name = match prop {
        Property::Cursor(_) => "cursor",
        Property::Unparsed(unparsed) => unparsed.property_id.name(),
        _ => return None,
    };
    if name != "cursor" {
        return None;
    }
    let full = prop.to_css_string(false, PrinterOptions::default()).ok()?;
    let value = full.split_once(':').map_or("", |(_, raw)| raw).trim();
    (!value.contains("var(")).then(|| value.to_string())
}

/// Whether `value` is a keyword the cascade handles rather than a shape.
fn is_keyword(value: &str) -> bool {
    ["auto", "inherit", "initial", "unset"]
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(value))
}

fn warn_once(value: &str) {
    let mut warned = WARNED.lock().unwrap_or_else(PoisonError::into_inner);
    if warned.insert(value.to_string()) {
        log_unsupported_cursor(value);
    }
}

/// Warns that `value` is not a supported `cursor` value and is ignored.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unsupported_cursor(value: &str) {
    tracing::warn!(value, "unsupported cursor value; ignoring");
}
