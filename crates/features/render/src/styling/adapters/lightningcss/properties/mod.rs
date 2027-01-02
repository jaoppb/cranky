//! Converts lightningcss property values into [`ComputedStyle`] fields, one submodule per
//! property family.
pub mod box_model;
pub mod calc;
pub mod color_font;
pub mod cursor;
pub mod custom_properties;
pub mod flex;
pub mod gradient;
pub mod grid;
pub mod lengths;
pub mod named_fonts;
pub mod object_fit;
pub mod overflow;
pub mod wrapping;

use box_model::{
    apply_border_properties, apply_margin_properties, apply_padding_properties,
    apply_sizing_properties,
};
use color_font::apply_color_and_font;
use color_font::css_wide_keyword;
pub(crate) use color_font::detect_inheritable_keywords;
use cursor::apply_cursor;
pub(crate) use custom_properties::{
    detect_custom_property_declarations, detect_pending_var_properties,
};
use flex::{apply_flex_container_properties, apply_flex_item_properties};
use grid::detect_grid_ends;
use grid::{
    apply_display_and_gap_properties, apply_grid_container_properties, apply_grid_item_properties,
};
pub(crate) use lengths::{detect_lengths, detect_relative_font_size};
pub(crate) use named_fonts::named_families;
use object_fit::apply_object_fit;
use overflow::apply_overflow;
use wrapping::apply_wrapping;

use crate::styling::domain::{ComputedStyle, Declarations, DeclaredValues, SubDeclarations};
use lightningcss::properties::Property;

/// Applies one list of declarations (either a rule's normal declarations or
/// its `!important` ones — callers keep the two separate so importance can
/// be tracked per matched rule in the cascade).
#[must_use]
pub(crate) fn parse_property_list(props: &[Property<'_>]) -> ComputedStyle {
    let mut style = ComputedStyle::default();

    for prop in props {
        let _ = apply_color_and_font(&mut style, prop)
            || apply_border_properties(&mut style, prop)
            || apply_padding_properties(&mut style, prop)
            || apply_margin_properties(&mut style, prop)
            || apply_sizing_properties(&mut style, prop)
            || apply_display_and_gap_properties(&mut style, prop)
            || apply_flex_container_properties(&mut style, prop)
            || apply_flex_item_properties(&mut style, prop)
            || apply_grid_container_properties(&mut style, prop)
            || apply_grid_item_properties(&mut style, prop)
            || apply_object_fit(&mut style, prop)
            || apply_overflow(&mut style, prop)
            || apply_cursor(&mut style, prop)
            || apply_wrapping(&mut style, prop);
    }

    style
}

/// What a run of declarations that use no `var()` declares: the parsed values with their
/// CSS-wide keywords, and the lengths and grid line ends kept apart from them.
#[must_use]
pub(crate) fn declared_parts(props: &[Property<'_>]) -> (DeclaredValues, SubDeclarations) {
    let values = DeclaredValues::new(
        parse_property_list(props),
        detect_inheritable_keywords(props),
    );
    let apart = SubDeclarations::new(detect_relative_font_size(props), detect_lengths(props))
        .with_grid_ends(detect_grid_ends(props));
    (values, apart)
}

/// What a substituted `var()` declaration declares, or `None` when lightningcss could not parse
/// its value as one of the property and it is no CSS-wide keyword.
#[must_use]
pub(crate) fn reparsed_declarations(props: &[Property<'_>]) -> Option<Declarations> {
    let (values, apart) = declared_parts(props);
    let rejected = props
        .iter()
        .any(|prop| matches!(prop, Property::Unparsed(_) | Property::Custom(_)));
    let has_keyword = props.iter().any(is_css_wide_keyword);
    // `object-fit` is unknown to lightningcss, so only its own applier can tell.
    let understood = values.declares_something() && props.iter().all(is_custom);
    (!rejected || has_keyword || understood).then(|| Declarations::from_parts(values, apart))
}

const fn is_custom(prop: &Property<'_>) -> bool {
    matches!(prop, Property::Custom(_))
}

fn is_css_wide_keyword(prop: &Property<'_>) -> bool {
    css_wide_keyword(prop).is_some()
}
