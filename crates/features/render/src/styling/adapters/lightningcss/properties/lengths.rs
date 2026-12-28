//! Reads every declared length, in any unit, so the cascade orders them all together and
//! resolves `em`/`rem` against the winning font size.

use super::box_model::{parse_length_str, parse_size_str};
use super::calc::{calc_from_length_percentage_or_auto, calc_from_max_size, calc_from_size};
use crate::styling::domain::{CssLength, DeclaredLength, DeclaredLengths, Side};
use lightningcss::properties::Property;
use lightningcss::properties::font::FontSize as LightningFontSize;
use lightningcss::properties::size::{MaxSize, Size};
use lightningcss::stylesheet::PrinterOptions;
use lightningcss::traits::ToCss;
use lightningcss::values::length::LengthPercentageOrAuto;

/// The declared `font-size`, if the last one used `em`/`rem`.
///
/// A `Pixels`/`%`/absolute keyword result means `color_font::apply_font_size`
/// already got it right, so there's nothing for the caller to correct.
/// Kept separate from `detect_lengths` below: font-size resolves
/// against the *parent's* size, not the element's own, so `DeclaredStyle`
/// treats it differently.
#[must_use]
pub(crate) fn detect_relative_font_size(props: &[Property<'_>]) -> Option<DeclaredLength> {
    props
        .iter()
        .rev()
        .find(|prop| matches!(prop, Property::FontSize(_)))
        .and_then(relative_font_size)
}

/// The `em`/`rem` length `prop` declares, if it is a `font-size` declared in one of those units.
fn relative_font_size(prop: &Property<'_>) -> Option<DeclaredLength> {
    let Property::FontSize(LightningFontSize::Length(length)) = prop else {
        return None;
    };
    let css_text = length
        .to_css_string(PrinterOptions::default())
        .unwrap_or_default();
    DeclaredLength::parse(&css_text)
        .filter(|len| matches!(len, DeclaredLength::Ems(_) | DeclaredLength::Rem(_)))
}

/// Scans a rule's raw declarations for the twenty length-bearing properties
/// `DeclaredLengths` tracks.
///
/// Everything but `font-size`, handled above since it needs different —
/// parent-relative, not own-element-relative — resolution.
///
/// Mirrors the matching in `box_model`/`flex`/`grid`'s ordinary property
/// appliers property-for-property, and reads each value as they do; what they
/// write to the length fields of `ComputedStyle` is overwritten by these.
#[must_use]
pub(crate) fn detect_lengths(props: &[Property<'_>]) -> DeclaredLengths {
    let mut lengths = DeclaredLengths::default();
    for prop in props {
        apply_sizing(&mut lengths, prop);
        apply_border(&mut lengths, prop);
        apply_spacing(&mut lengths, prop);
        apply_flex(&mut lengths, prop);
        apply_gap_longhand(&mut lengths, prop);
    }
    lengths
}

/// The pixels, or the `em`/`rem` length, a serialized scalar declares; anything unreadable is 0.
fn scalar_text(css_text: &str) -> DeclaredLength {
    match DeclaredLength::parse(css_text) {
        Some(length @ (DeclaredLength::Ems(_) | DeclaredLength::Rem(_))) => length,
        _ => DeclaredLength::Pixels(parse_length_str(css_text)),
    }
}

/// As `scalar_text`, for a value of a property that only ever holds a pixel scalar.
fn scalar(value: &impl ToCss) -> DeclaredLength {
    scalar_text(
        &value
            .to_css_string(PrinterOptions::default())
            .unwrap_or_default(),
    )
}

/// The length a size property declares, or `None` when it declares none (`none`).
fn sized(value: &impl ToCss) -> Option<DeclaredLength> {
    let css_text = value.to_css_string(PrinterOptions::default()).ok()?;
    match DeclaredLength::parse(&css_text) {
        Some(length @ (DeclaredLength::Ems(_) | DeclaredLength::Rem(_))) => Some(length),
        _ => parse_size_str(&css_text).map(from_css_length),
    }
}

const fn from_css_length(length: CssLength) -> DeclaredLength {
    match length {
        CssLength::Pixels(pixels) => DeclaredLength::Pixels(pixels),
        CssLength::Percent(percentage) => DeclaredLength::Percent(percentage),
        CssLength::Auto => DeclaredLength::Auto,
        CssLength::Calc { percent, px } => DeclaredLength::Calc {
            percent,
            px,
            ems: 0.0,
            rem: 0.0,
        },
    }
}

fn apply_sizing(lengths: &mut DeclaredLengths, prop: &Property<'_>) {
    match prop {
        Property::Width(size) => set_size(lengths, size, DeclaredLengths::set_width),
        Property::Height(size) => set_size(lengths, size, DeclaredLengths::set_height),
        Property::MinWidth(size) => set_size(lengths, size, DeclaredLengths::set_min_width),
        Property::MinHeight(size) => set_size(lengths, size, DeclaredLengths::set_min_height),
        Property::MaxWidth(size) => set_max_size(lengths, size, DeclaredLengths::set_max_width),
        Property::MaxHeight(size) => set_max_size(lengths, size, DeclaredLengths::set_max_height),
        _ => {}
    }
}

/// `calc()` is checked ahead of the plain em/rem/percent/auto scan: a
/// `calc()` value never matches that string-based grammar (it doesn't end
/// in a bare unit suffix), so the two checks are naturally mutually
/// exclusive — this is just the order that avoids wasting the (cheap)
/// string check on values already known to be `calc()`.
fn set_size(
    lengths: &mut DeclaredLengths,
    size: &Size,
    setter: fn(&mut DeclaredLengths, DeclaredLength),
) {
    if let Some(declared) = calc_from_size(size).or_else(|| sized(size)) {
        setter(lengths, declared);
    }
}

/// As `set_size`, for `max-width`/`max-height`'s separate `MaxSize` type.
fn set_max_size(
    lengths: &mut DeclaredLengths,
    size: &MaxSize,
    setter: fn(&mut DeclaredLengths, DeclaredLength),
) {
    if let Some(declared) = calc_from_max_size(size).or_else(|| sized(size)) {
        setter(lengths, declared);
    }
}

fn apply_border(lengths: &mut DeclaredLengths, prop: &Property<'_>) {
    match prop {
        Property::BorderRadius(radius, _) => {
            lengths.set_border_radius(scalar(&radius.top_left.0));
        }
        Property::BorderWidth(width) => {
            let sides = [&width.top, &width.right, &width.bottom, &width.left];
            for (side, width) in Side::ALL.into_iter().zip(sides) {
                lengths.set_border_width(side, scalar(width));
            }
        }
        Property::Border(border) => {
            for side in Side::ALL {
                lengths.set_border_width(side, scalar(&border.width));
            }
        }
        _ => apply_border_side(lengths, prop),
    }
}

/// The width a `border-<side>` shorthand or `border-<side>-width` longhand declares.
fn apply_border_side(lengths: &mut DeclaredLengths, prop: &Property<'_>) {
    let (side, width) = match prop {
        Property::BorderTop(border) => (Side::Top, &border.width),
        Property::BorderRight(border) => (Side::Right, &border.width),
        Property::BorderBottom(border) => (Side::Bottom, &border.width),
        Property::BorderLeft(border) => (Side::Left, &border.width),
        Property::BorderTopWidth(width) => (Side::Top, width),
        Property::BorderRightWidth(width) => (Side::Right, width),
        Property::BorderBottomWidth(width) => (Side::Bottom, width),
        Property::BorderLeftWidth(width) => (Side::Left, width),
        _ => return,
    };
    lengths.set_border_width(side, scalar(width));
}

fn apply_flex(lengths: &mut DeclaredLengths, prop: &Property<'_>) {
    match prop {
        Property::FlexBasis(basis, _) => set_flex_basis(lengths, basis),
        Property::Flex(flex, _) => set_flex_basis(lengths, &flex.basis),
        Property::Gap(gap) => {
            lengths.set_gap(scalar(&gap.row));
            lengths.set_row_gap(scalar(&gap.row));
            lengths.set_column_gap(scalar(&gap.column));
        }
        _ => {}
    }
}

fn set_flex_basis(lengths: &mut DeclaredLengths, value: &LengthPercentageOrAuto) {
    if let Some(declared) = calc_from_length_percentage_or_auto(value).or_else(|| sized(value)) {
        lengths.set_flex_basis(declared);
    }
}

/// `column-gap`/`row-gap` longhands: like the ordinary applier in
/// `grid::container`, matched by serialized property name rather than a
/// typed variant.
fn apply_gap_longhand(lengths: &mut DeclaredLengths, prop: &Property<'_>) {
    let Ok(full) = prop.to_css_string(false, PrinterOptions::default()) else {
        return;
    };
    let (name, val) = full
        .split_once(':')
        .map_or(("", full.as_str()), |(property, value)| {
            (property.trim(), value.trim())
        });
    match name {
        "column-gap" => lengths.set_column_gap(scalar_text(val)),
        "row-gap" => lengths.set_row_gap(scalar_text(val)),
        _ => {}
    }
}

/// `padding` and `margin`, side by side.
/// No `calc()` support here (unlike width/height/flex-basis): a `calc()` value
/// reads as 0, as the ordinary pipeline reads it.
fn apply_spacing(lengths: &mut DeclaredLengths, prop: &Property<'_>) {
    apply_padding(lengths, prop);
    apply_margin(lengths, prop);
}

/// `padding` and its per-side longhands.
fn apply_padding(lengths: &mut DeclaredLengths, prop: &Property<'_>) {
    match prop {
        Property::Padding(padding) => {
            lengths.set_padding_top(scalar(&padding.top));
            lengths.set_padding_right(scalar(&padding.right));
            lengths.set_padding_bottom(scalar(&padding.bottom));
            lengths.set_padding_left(scalar(&padding.left));
        }
        Property::PaddingTop(value) => lengths.set_padding_top(scalar(value)),
        Property::PaddingRight(value) => lengths.set_padding_right(scalar(value)),
        Property::PaddingBottom(value) => lengths.set_padding_bottom(scalar(value)),
        Property::PaddingLeft(value) => lengths.set_padding_left(scalar(value)),
        _ => {}
    }
}

/// `margin` and its per-side longhands.
fn apply_margin(lengths: &mut DeclaredLengths, prop: &Property<'_>) {
    match prop {
        Property::Margin(margin) => {
            lengths.set_margin_top(scalar(&margin.top));
            lengths.set_margin_right(scalar(&margin.right));
            lengths.set_margin_bottom(scalar(&margin.bottom));
            lengths.set_margin_left(scalar(&margin.left));
        }
        Property::MarginTop(value) => lengths.set_margin_top(scalar(value)),
        Property::MarginRight(value) => lengths.set_margin_right(scalar(value)),
        Property::MarginBottom(value) => lengths.set_margin_bottom(scalar(value)),
        Property::MarginLeft(value) => lengths.set_margin_left(scalar(value)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styling::adapters::lightningcss::LightningCssAdapter;
    use crate::styling::domain::cascade::declared_lengths_apply::FontSizeBases;
    use crate::styling::domain::{ComputedStyle, CssLength, StyleSheetName};
    use crate::styling::ports::CssParserPort;
    use cranky_config::domain::FontSize;
    use lightningcss::rules::CssRule;
    use lightningcss::stylesheet::{ParserOptions, StyleSheet};

    fn declarations(css: &str) -> Vec<Property<'_>> {
        let sheet = StyleSheet::parse(css, ParserOptions::default()).unwrap();
        let CssRule::Style(style_rule) = sheet.rules.0.first().unwrap() else {
            panic!("expected a style rule");
        };
        style_rule.declarations.declarations.clone()
    }

    #[test]
    fn test_detects_em_width_and_px_height() {
        let props = declarations("bar { width: 2em; height: 10px; }");
        let lengths = detect_lengths(&props);

        let mut computed = ComputedStyle::default();
        lengths.apply(
            &mut computed,
            FontSizeBases::new(FontSize::new(10.0), FontSize::new(14.0)),
        );

        assert_eq!(computed.width(), Some(CssLength::Pixels(20.0)));
        assert_eq!(computed.height(), Some(CssLength::Pixels(10.0)));
    }

    #[test]
    fn test_relative_font_size_is_only_an_em_or_rem_one() {
        let font_size = |css| detect_relative_font_size(&declarations(css));
        assert_eq!(
            font_size("bar { font-size: 1.5em; }"),
            Some(DeclaredLength::Ems(1.5))
        );
        assert_eq!(
            font_size("bar { font-size: 2rem; }"),
            Some(DeclaredLength::Rem(2.0))
        );
        assert_eq!(font_size("bar { font-size: 12px; }"), None);
        assert_eq!(font_size("bar { font-size: 50%; }"), None);
        assert_eq!(font_size("bar { width: 2em; }"), None);
    }

    /// The last `font-size` decides, whatever unit an earlier one used.
    #[test]
    fn test_relative_font_size_is_the_last_declaration_when_relative() {
        let props = declarations("bar { font-size: 3em; width: 2em; font-size: 4rem; }");
        assert_eq!(
            detect_relative_font_size(&props),
            Some(DeclaredLength::Rem(4.0))
        );
        let props = declarations("bar { font-size: 3em; font-size: 12px; }");
        assert_eq!(detect_relative_font_size(&props), None);
    }

    #[test]
    fn test_detects_rem_padding_per_side() {
        let props = declarations("bar { padding: 1rem 0 0 0; }");
        let lengths = detect_lengths(&props);

        let mut computed = ComputedStyle::default();
        lengths.apply(
            &mut computed,
            FontSizeBases::new(FontSize::new(10.0), FontSize::new(20.0)),
        );

        assert_eq!(
            computed
                .padding()
                .map(crate::layout_engine::domain::BoxMargin::top),
            Some(20.0)
        );
    }

    #[test]
    fn test_parser_still_accepts_these_rules() {
        // Sanity check that the adapter as a whole still parses fine with
        // em/rem present, independent of this module's own logic.
        let parser = LightningCssAdapter::new();
        assert!(
            parser
                .parse_stylesheet(
                    StyleSheetName::new("test").unwrap(),
                    "bar { padding: 1em 0.5rem; gap: 1em; }",
                )
                .is_ok()
        );
    }
}
