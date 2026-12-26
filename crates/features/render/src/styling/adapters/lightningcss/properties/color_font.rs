//! Applies colours, backgrounds, opacity, fonts and `text-align`, and detects CSS-wide keywords
//! on the inherited properties.
use crate::styling::domain::{
    ComputedStyle, CssWideKeyword, InheritableKeywords, Opacity, StyleWeight,
};
use core::ops::Deref;
use cranky_config::domain::{FontFamily, FontSize, FontWeight};
use cranky_primitives::TextAlign;
use cranky_primitives::color::{Color, DrawingColor};
use cranky_primitives::numeric::f32_to_u32;
use lightningcss::properties::Property;
use lightningcss::properties::background::Background;
use lightningcss::properties::font::{
    AbsoluteFontSize, AbsoluteFontWeight, FontFamily as LightningFontFamily,
    FontSize as LightningFontSize, FontWeight as LightningFontWeight,
};
use lightningcss::properties::text::TextAlign as LightningTextAlign;
use lightningcss::stylesheet::PrinterOptions;
use lightningcss::traits::ToCss;
use lightningcss::values::color::CssColor as LightningCssColor;

pub(crate) fn apply_color_and_font(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    match prop {
        Property::BackgroundColor(color) => set_solid(style, color, ComputedStyle::set_background),
        Property::Color(color) => set_solid(style, color, ComputedStyle::set_color),
        Property::AccentColor(color) => apply_accent_color(style, color),
        Property::FontFamily(families) => apply_font_family(style, families),
        Property::TextAlign(align) => apply_text_align(style, *align),
        Property::FontSize(size) => apply_font_size(style, size),
        Property::FontWeight(weight) => apply_font_weight(style, weight),
        Property::Background(backgrounds) => apply_background(style, backgrounds),
        Property::Opacity(opacity) => apply_opacity(style, opacity),
        _ => return false,
    }
    true
}

/// Writes `color` as a solid colour through `setter` when it converts, and leaves the field
/// otherwise.
fn set_solid(
    style: &mut ComputedStyle,
    color: &LightningCssColor,
    setter: fn(&mut ComputedStyle, DrawingColor),
) {
    if let Some(solid) = convert_color(color) {
        setter(style, DrawingColor::Solid(solid));
    }
}

/// Sets `accent-color` from its serialized text, which may not parse (`auto`).
fn apply_accent_color(style: &mut ComputedStyle, color: &impl ToCss) {
    let css_text = color
        .to_css_string(PrinterOptions::default())
        .unwrap_or_default();
    if let Ok(accent_color) = DrawingColor::parse(css_text.trim()) {
        style.set_accent_color(accent_color);
    }
}

/// Sets the first family of the list, without its quotes.
fn apply_font_family(style: &mut ComputedStyle, families: &[LightningFontFamily<'_>]) {
    if let Some(name) = first_family_name(families) {
        style.set_font_family(FontFamily::new(name));
    }
}

/// The first family of a `font-family` list, without its quotes, or `None` when the list is
/// empty or is a CSS-wide keyword (which lightningcss reads as a family name; written in quotes
/// it is one).
pub(super) fn first_family_name(families: &[LightningFontFamily<'_>]) -> Option<String> {
    let written = families
        .first()?
        .to_css_string(PrinterOptions::default())
        .unwrap_or_default();
    keyword_of(&written)
        .is_none()
        .then(|| written.trim_matches('"').trim_matches('\'').to_string())
}

/// Sets `font-weight`; a number outside 1 to 1000 leaves it undeclared.
fn apply_font_weight(style: &mut ComputedStyle, weight: &LightningFontWeight) {
    let declared = match weight {
        LightningFontWeight::Absolute(absolute) => {
            absolute_weight(absolute).map(StyleWeight::Absolute)
        }
        LightningFontWeight::Bolder => Some(StyleWeight::Bolder),
        LightningFontWeight::Lighter => Some(StyleWeight::Lighter),
    };
    if let Some(declared) = declared {
        style.set_font_weight(declared);
    }
}

fn absolute_weight(weight: &AbsoluteFontWeight) -> Option<FontWeight> {
    match weight {
        AbsoluteFontWeight::Normal => Some(FontWeight::NORMAL),
        AbsoluteFontWeight::Bold => Some(FontWeight::BOLD),
        AbsoluteFontWeight::Weight(number) if (1.0..=1000.0).contains(number) => {
            u16::try_from(f32_to_u32(number.round()))
                .ok()
                .and_then(FontWeight::new)
        }
        AbsoluteFontWeight::Weight(_) => None,
    }
}

/// Sets `text-align` when it is one of the keywords the painter honours.
const fn apply_text_align(style: &mut ComputedStyle, align: LightningTextAlign) {
    if let Some(text_align) = convert_text_align(align) {
        style.set_text_align(text_align);
    }
}

/// Sets the background from the whole shorthand when it reads as a drawing colour, else from the
/// first layer's colour.
fn apply_background<'i>(
    style: &mut ComputedStyle,
    backgrounds: &(impl ToCss + Deref<Target = [Background<'i>]>),
) {
    let css_text = backgrounds
        .to_css_string(PrinterOptions::default())
        .unwrap_or_default();
    if let Ok(background) = DrawingColor::parse(css_text.trim()) {
        style.set_background(background);
    } else if let Some(first) = backgrounds.first()
        && let Some(background_color) = convert_color(&first.color)
    {
        style.set_background(DrawingColor::Solid(background_color));
    }
}

/// Sets the opacity when it serializes to a number in `0..=1`.
fn apply_opacity(style: &mut ComputedStyle, opacity: &impl ToCss) {
    let css_text = opacity
        .to_css_string(PrinterOptions::default())
        .unwrap_or_default();
    if let Ok(amount) = css_text.parse::<f32>()
        && let Ok(val) = Opacity::new(amount)
    {
        style.set_opacity(val);
    }
}

/// Only the three keywords the painter honours; `start`/`end`/`justify`
/// and friends leave the property undeclared.
const fn convert_text_align(align: LightningTextAlign) -> Option<TextAlign> {
    match align {
        LightningTextAlign::Left => Some(TextAlign::Left),
        LightningTextAlign::Center => Some(TextAlign::Center),
        LightningTextAlign::Right => Some(TextAlign::Right),
        _ => None,
    }
}

pub(crate) fn apply_font_size(style: &mut ComputedStyle, size: &LightningFontSize) {
    match size {
        LightningFontSize::Length(length) => {
            let px = super::box_model::parse_length_str(
                &length
                    .to_css_string(PrinterOptions::default())
                    .unwrap_or_default(),
            );
            style.set_font_size(FontSize::new(px));
        }
        LightningFontSize::Absolute(abs) => {
            let px = match abs {
                AbsoluteFontSize::XXSmall => 9.0,
                AbsoluteFontSize::XSmall => 10.0,
                AbsoluteFontSize::Small => 12.0,
                AbsoluteFontSize::Medium => 14.0,
                AbsoluteFontSize::Large => 18.0,
                AbsoluteFontSize::XLarge => 24.0,
                AbsoluteFontSize::XXLarge => 32.0,
                AbsoluteFontSize::XXXLarge => 48.0,
            };
            style.set_font_size(FontSize::new(px));
        }
        LightningFontSize::Relative(_) => {}
    }
}

/// Scans a rule's raw declarations for a CSS-wide keyword.
///
/// Looks for `inherit`, `initial`, or `unset` on any of the eight properties
/// this renderer inherits, and for `cursor: auto`, its initial value. A property that failed its normal value grammar
/// falls back to `Property::Unparsed` (lightningcss's catch-all for exactly
/// this case), which is where these keywords actually live.
#[must_use]
pub(crate) fn detect_inheritable_keywords(props: &[Property<'_>]) -> InheritableKeywords {
    let mut found = InheritableKeywords::default();
    for prop in props {
        let name = match prop {
            Property::Unparsed(unparsed) => unparsed.property_id.name(),
            Property::FontFamily(_) => "font-family",
            Property::Cursor(_) => "cursor",
            _ => continue,
        };
        let keyword = css_wide_keyword(prop).or_else(|| super::cursor::auto_keyword(prop));
        let Some(keyword) = keyword else {
            continue;
        };
        match name {
            "color" => found.color = Some(keyword),
            "accent-color" => found.accent_color = Some(keyword),
            "font-family" => found.font_family = Some(keyword),
            "font-size" => found.font_size = Some(keyword),
            "font-weight" => found.font_weight = Some(keyword),
            "text-align" => found.text_align = Some(keyword),
            "cursor" => found.cursor = Some(keyword),
            "white-space" => found.white_space = Some(keyword),
            _ => {}
        }
    }
    found
}

pub(super) fn css_wide_keyword(prop: &Property<'_>) -> Option<CssWideKeyword> {
    let full = prop.to_css_string(false, PrinterOptions::default()).ok()?;
    let value = full
        .split_once(':')
        .map_or(full.as_str(), |(_, raw_value)| raw_value)
        .trim();
    keyword_of(value)
}

/// The CSS-wide keyword `value` is, if it is one.
const fn keyword_of(value: &str) -> Option<CssWideKeyword> {
    if value.eq_ignore_ascii_case("inherit") || value.eq_ignore_ascii_case("unset") {
        Some(CssWideKeyword::Inherit)
    } else if value.eq_ignore_ascii_case("initial") {
        Some(CssWideKeyword::Initial)
    } else {
        None
    }
}

#[must_use]
pub(crate) fn convert_color(color: &LightningCssColor) -> Option<Color> {
    if let LightningCssColor::RGBA(rgba) = color {
        Some(Color::rgb(rgba.red, rgba.green, rgba.blue).with_alpha(rgba.alpha))
    } else {
        let raw = color.to_css_string(PrinterOptions::default()).ok()?;
        if let Ok(DrawingColor::Solid(solid_color)) = DrawingColor::parse(&raw) {
            Some(solid_color)
        } else {
            None
        }
    }
}
