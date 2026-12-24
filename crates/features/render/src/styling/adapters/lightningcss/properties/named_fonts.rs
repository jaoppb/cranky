//! The font families a rule names, so that a family no font provides can be reported.
use super::color_font::first_family_name;
use super::custom_properties::detect_custom_property_declarations;
use cranky_config::domain::FontFamily;
use lightningcss::properties::Property;
use lightningcss::rules::CssRule;
use lightningcss::stylesheet::{ParserOptions, StyleSheet};

/// The custom property the built-in sheets keep the default font in.
const FONT_TOKEN: &str = "--font-family";

/// The families that need no installed font of that name.
const GENERIC_FAMILIES: [&str; 5] = ["serif", "sans-serif", "monospace", "cursive", "fantasy"];

/// The families `declarations` name, in `font-family` or in the `--font-family` token: the
/// first of each list, leaving out generic names, CSS-wide keywords and values using `var()`.
#[must_use]
pub(crate) fn named_families(declarations: &[Property<'_>]) -> Vec<FontFamily> {
    let written = declarations.iter().filter_map(family_of);
    let token = detect_custom_property_declarations(declarations)
        .get(FONT_TOKEN)
        .and_then(|value| token_family(value));
    written
        .chain(token)
        .filter(|name| !is_generic(name))
        .map(FontFamily::new)
        .collect()
}

/// The family a `font-family` declaration names.
fn family_of(declaration: &Property<'_>) -> Option<String> {
    let Property::FontFamily(families) = declaration else {
        return None;
    };
    first_family_name(families)
}

/// The family the text of the token names, read as `font-family` would read it.
fn token_family(value: &str) -> Option<String> {
    let css = format!("x{{font-family:{value};}}");
    let sheet = StyleSheet::parse(&css, ParserOptions::default()).ok()?;
    let Some(CssRule::Style(rule)) = sheet.rules.0.first() else {
        return None;
    };
    rule.declarations.declarations.iter().find_map(family_of)
}

fn is_generic(name: &str) -> bool {
    GENERIC_FAMILIES
        .iter()
        .any(|generic| name.eq_ignore_ascii_case(generic))
}
