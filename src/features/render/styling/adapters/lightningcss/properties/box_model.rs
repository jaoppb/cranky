//! Box-model properties: borders, sizes, padding and margin.
//!
//! Also parses serialized CSS lengths into pixels or `CssLength`, taking `em`/`rem` as 16px
//! until the cascade resolves them against the real font size.

use super::color_font::convert_color;
use super::gradient::gradient_from_image;
use crate::features::render::layout_engine::domain::BoxMargin;
use crate::features::render::styling::domain::{ComputedStyle, CssLength};
use crate::shared::config::domain::AxisMargins;
use crate::shared::config::domain::{BorderRadius, BorderSize};
use crate::shared::primitives::color::DrawingColor;
use lightningcss::properties::Property;
use lightningcss::properties::border::Border;
use lightningcss::stylesheet::PrinterOptions;
use lightningcss::traits::ToCss;
use lightningcss::values::color::CssColor;
use lightningcss::values::image::Image;
use lightningcss::values::length::LengthPercentageOrAuto;

#[must_use]
pub(crate) fn parse_size_str(text: &str) -> Option<CssLength> {
    let trimmed = text.trim();
    if trimmed == "auto" {
        Some(CssLength::Auto)
    } else if let Some(pct) = trimmed.strip_suffix('%') {
        pct.trim()
            .parse::<f32>()
            .ok()
            .and_then(|percentage| CssLength::percent(percentage).ok())
    } else if trimmed == "none" {
        None
    } else {
        let px = parse_length_str(trimmed);
        CssLength::px(px).ok()
    }
}

#[must_use]
pub(crate) fn parse_length_str(text: &str) -> f32 {
    let text = text.trim();
    if let Some(num) = text.strip_suffix("px") {
        return num.trim().parse::<f32>().unwrap_or(0.0);
    }
    if let Some(num) = text.strip_suffix("rem") {
        return num.trim().parse::<f32>().unwrap_or(0.0) * 16.0;
    }
    if let Some(num) = text.strip_suffix("em") {
        return num.trim().parse::<f32>().unwrap_or(0.0) * 16.0;
    }
    text.parse::<f32>().unwrap_or(0.0)
}

#[must_use]
pub(crate) fn length_to_f64(len: &LengthPercentageOrAuto) -> f64 {
    let css_text = len
        .to_css_string(PrinterOptions::default())
        .unwrap_or_default();
    f64::from(parse_length_str(&css_text))
}

pub(crate) fn apply_border_properties(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    match prop {
        Property::Border(border) => apply_border(style, border),
        Property::BorderRadius(radius, _) => {
            style.set_border_radius(BorderRadius::new(css_pixels(&radius.top_left.0)));
        }
        Property::BorderWidth(width) => {
            style.set_border_size(BorderSize::new(css_pixels(&width.top)));
        }
        // A real `border-color` value is always one to four `<color>`s,
        // never a gradient — no string round-trip needed.
        Property::BorderColor(color) => apply_border_color(style, &color.top),
        Property::BorderImageSource(image) => apply_border_image(style, image),
        // Only the `source` longhand is implemented — `slice`/`width`/
        // `outset`/`repeat` (9-slice image compositing) have no
        // equivalent in this renderer and are silently left at their
        // defaults rather than attempted.
        Property::BorderImage(border_image, _) => apply_border_image(style, &border_image.source),
        _ => return false,
    }
    true
}

pub(crate) fn apply_border(style: &mut ComputedStyle, border: &Border) {
    style.set_border_size(BorderSize::new(css_pixels(&border.width)));
    apply_border_color(style, &border.color);
}

/// Sets a solid border colour when `color` converts to one, and leaves the declared one otherwise.
fn apply_border_color(style: &mut ComputedStyle, color: &CssColor) {
    if let Some(solid) = convert_color(color) {
        style.set_border_color(DrawingColor::Solid(solid));
    }
}

/// Sets the border colour from a gradient image, and leaves the declared one for any other image.
fn apply_border_image(style: &mut ComputedStyle, image: &Image<'_>) {
    if let Some(gradient) = gradient_from_image(image) {
        style.set_border_color(gradient);
    }
}

/// The pixels a length serializes to, `em`/`rem` taken as 16px and anything unreadable as 0.
fn css_pixels(length: &impl ToCss) -> f32 {
    parse_length_str(
        &length
            .to_css_string(PrinterOptions::default())
            .unwrap_or_default(),
    )
}

pub(crate) fn apply_sizing_properties(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    match prop {
        Property::Width(size) => set_size(style, size, ComputedStyle::set_width),
        Property::Height(size) => set_size(style, size, ComputedStyle::set_height),
        Property::MinWidth(size) => set_size(style, size, ComputedStyle::set_min_width),
        Property::MaxWidth(size) => set_size(style, size, ComputedStyle::set_max_width),
        Property::MinHeight(size) => set_size(style, size, ComputedStyle::set_min_height),
        Property::MaxHeight(size) => set_size(style, size, ComputedStyle::set_max_height),
        _ => return false,
    }
    true
}

/// Writes `size` through `setter` when it serializes to a length, and leaves the field otherwise
/// (`none`).
fn set_size(
    style: &mut ComputedStyle,
    size: &impl ToCss,
    setter: fn(&mut ComputedStyle, CssLength),
) {
    let css_text = size
        .to_css_string(PrinterOptions::default())
        .unwrap_or_default();
    if let Some(length) = parse_size_str(&css_text) {
        setter(style, length);
    }
}

pub(crate) fn apply_padding_properties(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    let padding = match prop {
        Property::Padding(padding) => {
            box_from_sides([&padding.top, &padding.right, &padding.bottom, &padding.left])
        }
        Property::PaddingTop(len) => with_side(style.padding(), Side::Top, len),
        Property::PaddingRight(len) => with_side(style.padding(), Side::Right, len),
        Property::PaddingBottom(len) => with_side(style.padding(), Side::Bottom, len),
        Property::PaddingLeft(len) => with_side(style.padding(), Side::Left, len),
        _ => return false,
    };
    style.set_padding(padding);
    true
}

pub(crate) fn apply_margin_properties(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    let margin = match prop {
        Property::Margin(margin) => {
            box_from_sides([&margin.top, &margin.right, &margin.bottom, &margin.left])
        }
        Property::MarginTop(len) => with_side(style.margin(), Side::Top, len),
        Property::MarginRight(len) => with_side(style.margin(), Side::Right, len),
        Property::MarginBottom(len) => with_side(style.margin(), Side::Bottom, len),
        Property::MarginLeft(len) => with_side(style.margin(), Side::Left, len),
        _ => return false,
    };
    style.set_margin(margin);
    true
}

/// The side of a box a longhand such as `padding-top` writes.
#[derive(Debug, Clone, Copy)]
enum Side {
    /// `*-top`.
    Top,
    /// `*-right`.
    Right,
    /// `*-bottom`.
    Bottom,
    /// `*-left`.
    Left,
}

/// The box a four-side shorthand declares, its sides in CSS order: top, right, bottom, left.
fn box_from_sides([top, right, bottom, left]: [&LengthPercentageOrAuto; 4]) -> BoxMargin {
    BoxMargin::new(
        AxisMargins::new(length_to_f64(top), length_to_f64(bottom)),
        AxisMargins::new(length_to_f64(left), length_to_f64(right)),
    )
}

/// `current` (zero on every side when undeclared) with only `side` replaced by `length`.
fn with_side(
    current: Option<&BoxMargin>,
    side: Side,
    length: &LengthPercentageOrAuto,
) -> BoxMargin {
    let value = length_to_f64(length);
    let current = current.cloned().unwrap_or_default();
    let (mut top, mut right) = (current.top(), current.right());
    let (mut bottom, mut left) = (current.bottom(), current.left());
    match side {
        Side::Top => top = value,
        Side::Right => right = value,
        Side::Bottom => bottom = value,
        Side::Left => left = value,
    }
    BoxMargin::new(AxisMargins::new(top, bottom), AxisMargins::new(left, right))
}
