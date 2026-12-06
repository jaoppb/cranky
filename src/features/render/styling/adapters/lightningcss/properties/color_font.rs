//! Applies colours, backgrounds, opacity, fonts and `text-align`, and detects CSS-wide keywords
//! on the inherited properties.
use crate::features::render::styling::domain::{
    ComputedStyle, CssWideKeyword, InheritableKeywords, Opacity,
};
use crate::shared::config::domain::{FontFamily, FontSize};
use crate::shared::primitives::TextAlign;
use crate::shared::primitives::color::{Color, DrawingColor};
use core::ops::Deref;
use lightningcss::properties::Property;
use lightningcss::properties::background::Background;
use lightningcss::properties::font::{
    AbsoluteFontSize, FontFamily as LightningFontFamily, FontSize as LightningFontSize,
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
    if let Some(first) = families.first() {
        let name = first
            .to_css_string(PrinterOptions::default())
            .unwrap_or_default();
        let trimmed = name.trim_matches('"').trim_matches('\'').to_string();
        style.set_font_family(FontFamily::new(trimmed));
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
/// Looks for `inherit`, `initial`, or `unset` on any of the five properties
/// this renderer inherits. A property that failed its normal value grammar
/// falls back to `Property::Unparsed` (lightningcss's catch-all for exactly
/// this case), which is where these keywords actually live.
#[must_use]
pub(crate) fn detect_inheritable_keywords(props: &[Property<'_>]) -> InheritableKeywords {
    let mut found = InheritableKeywords::default();
    for prop in props {
        let Property::Unparsed(unparsed) = prop else {
            continue;
        };
        let Some(keyword) = css_wide_keyword(prop) else {
            continue;
        };
        match unparsed.property_id.name() {
            "color" => found.color = Some(keyword),
            "accent-color" => found.accent_color = Some(keyword),
            "font-family" => found.font_family = Some(keyword),
            "font-size" => found.font_size = Some(keyword),
            "text-align" => found.text_align = Some(keyword),
            _ => {}
        }
    }
    found
}

fn css_wide_keyword(prop: &Property<'_>) -> Option<CssWideKeyword> {
    let full = prop.to_css_string(false, PrinterOptions::default()).ok()?;
    let value = full
        .split_once(':')
        .map_or(full.as_str(), |(_, raw_value)| raw_value)
        .trim();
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
