//! Converts lightningcss property values into [`ComputedStyle`] fields, one submodule per
//! property family.
pub mod box_model;
pub mod calc;
pub mod color_font;
pub mod custom_properties;
pub mod flex;
pub mod gradient;
pub mod grid;
pub mod object_fit;
pub mod relative_lengths;

use box_model::{
    apply_border_properties, apply_margin_properties, apply_padding_properties,
    apply_sizing_properties,
};
use color_font::apply_color_and_font;
pub(crate) use color_font::detect_inheritable_keywords;
pub(crate) use custom_properties::{
    detect_custom_property_declarations, detect_pending_var_properties,
};
use flex::{apply_flex_container_properties, apply_flex_item_properties};
use grid::{
    apply_display_and_gap_properties, apply_grid_container_properties, apply_grid_item_properties,
};
use object_fit::apply_object_fit;
pub(crate) use relative_lengths::{detect_relative_font_size, detect_relative_lengths};

use crate::styling::domain::ComputedStyle;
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
            || apply_object_fit(&mut style, prop);
    }

    style
}
