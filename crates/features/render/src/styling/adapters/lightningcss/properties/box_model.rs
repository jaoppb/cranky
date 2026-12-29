//! Box-model properties: borders, sizes, padding and margin.
//!
//! Also parses serialized CSS lengths into pixels or `CssLength`, taking `em`/`rem` as 16px
//! until the cascade resolves them against the real font size.

use super::color_font::convert_color;
use super::gradient::gradient_from_image;
use crate::layout_engine::domain::BoxMargin;
use crate::styling::domain::{BackgroundClip, BoxSizing, ComputedStyle, CssLength, Side};
use cranky_config::domain::AxisMargins;
use cranky_config::domain::{BorderRadius, BorderSize};
use cranky_primitives::color::DrawingColor;
use lightningcss::properties::Property;
use lightningcss::properties::background::BackgroundClip as CssBackgroundClip;
use lightningcss::properties::border::{GenericBorder, LineStyle};
use lightningcss::properties::size::BoxSizing as CssBoxSizing;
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
        Property::Border(border) => apply_border(style, &Side::ALL, border),
        Property::BorderRadius(radius, _) => {
            style.set_border_radius(BorderRadius::new(css_pixels(&radius.top_left.0)));
        }
        Property::BoxSizing(sizing, _) => style.set_box_sizing(box_sizing(*sizing)),
        Property::BackgroundClip(clips, _) => apply_background_clip(style, clips),
        // Only the `source` longhand is implemented — `slice`/`width`/
        // `outset`/`repeat` (9-slice image compositing) have no
        // equivalent in this renderer and are silently left at their
        // defaults rather than attempted.
        Property::BorderImageSource(image) => apply_border_image(style, image),
        Property::BorderImage(border_image, _) => apply_border_image(style, &border_image.source),
        _ => return apply_border_widths(style, prop) || apply_border_sides(style, prop),
    }
    true
}

/// `border-width` and its per-side longhands.
fn apply_border_widths(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    let (side, width) = match prop {
        Property::BorderWidth(width) => {
            let sides = [&width.top, &width.right, &width.bottom, &width.left];
            for (side, width) in Side::ALL.into_iter().zip(sides) {
                set_width(style, side, width);
            }
            return true;
        }
        Property::BorderTopWidth(width) => (Side::Top, width),
        Property::BorderRightWidth(width) => (Side::Right, width),
        Property::BorderBottomWidth(width) => (Side::Bottom, width),
        Property::BorderLeftWidth(width) => (Side::Left, width),
        _ => return false,
    };
    set_width(style, side, width);
    true
}

/// The `border-<side>` shorthands, and `border-color` with its per-side longhands.
fn apply_border_sides(style: &mut ComputedStyle, prop: &Property<'_>) -> bool {
    match prop {
        Property::BorderTop(border) => apply_border(style, &[Side::Top], border),
        Property::BorderRight(border) => apply_border(style, &[Side::Right], border),
        Property::BorderBottom(border) => apply_border(style, &[Side::Bottom], border),
        Property::BorderLeft(border) => apply_border(style, &[Side::Left], border),
        // A real `border-color` value is always one to four `<color>`s,
        // never a gradient — no string round-trip needed.
        Property::BorderColor(color) => {
            let sides = [&color.top, &color.right, &color.bottom, &color.left];
            for (side, color) in Side::ALL.into_iter().zip(sides) {
                apply_border_color(style, side, color);
            }
        }
        Property::BorderTopColor(color) => apply_border_color(style, Side::Top, color),
        Property::BorderRightColor(color) => apply_border_color(style, Side::Right, color),
        Property::BorderBottomColor(color) => apply_border_color(style, Side::Bottom, color),
        Property::BorderLeftColor(color) => apply_border_color(style, Side::Left, color),
        _ => return false,
    }
    true
}

/// Sets the width and colour a `border` shorthand, or one of its sides, gives `sides`.
fn apply_border<const PROPERTY: u8>(
    style: &mut ComputedStyle,
    sides: &[Side],
    border: &GenericBorder<LineStyle, PROPERTY>,
) {
    for &side in sides {
        set_width(style, side, &border.width);
        apply_border_color(style, side, &border.color);
    }
}

fn set_width(style: &mut ComputedStyle, side: Side, width: &impl ToCss) {
    style.set_border_width(side, BorderSize::new(css_pixels(width)));
}

/// Takes the first layer's clip: there is one background. `content-box` and `text` are not
/// drawn and leave the clip as it was.
const fn apply_background_clip(style: &mut ComputedStyle, clips: &[CssBackgroundClip]) {
    match clips.first() {
        Some(CssBackgroundClip::BorderBox) => {
            style.set_background_clip(BackgroundClip::BorderBox);
        }
        Some(CssBackgroundClip::PaddingBox) => {
            style.set_background_clip(BackgroundClip::PaddingBox);
        }
        _ => {}
    }
}

const fn box_sizing(declared: CssBoxSizing) -> BoxSizing {
    match declared {
        CssBoxSizing::BorderBox => BoxSizing::BorderBox,
        CssBoxSizing::ContentBox => BoxSizing::ContentBox,
    }
}

/// Sets a solid border colour when `color` converts to one, and leaves the declared one otherwise.
fn apply_border_color(style: &mut ComputedStyle, side: Side, color: &CssColor) {
    if let Some(solid) = convert_color(color) {
        style.set_border_color(side, DrawingColor::Solid(solid));
    }
}

/// Sets the border colour from a gradient image, and leaves the declared one for any other image.
fn apply_border_image(style: &mut ComputedStyle, image: &Image<'_>) {
    if let Some(gradient) = gradient_from_image(image) {
        for side in Side::ALL {
            style.set_border_color(side, gradient.clone());
        }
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
