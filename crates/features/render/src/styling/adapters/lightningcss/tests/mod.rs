mod auto_size;
mod bar_selector;
mod basic;
mod cascade;
mod cascade_order;
mod cursor;
mod embed_sizing;
mod font_weight;
mod grid_selectors;
mod inheritance;
mod layout_integration;
mod overflow;
mod property_appliers;
mod property_box_model;
mod property_color_font;
mod property_flex;
mod property_grid_container;
mod property_grid_item;
mod root_and_fonts;
mod rule_entries;
mod selector_compilation;
mod selectors;
mod support;
mod text_align;
mod vdom_bridge;
mod wrapping;

use crate::styling::adapters::lightningcss::LightningCssAdapter;
use crate::styling::domain::{
    ComputedStyle, ElementIdentity, ElementQuery, InheritedStyle, StyleSheetName,
};
use crate::styling::ports::CssParserPort;

/// The style a `flex` element ends up with when `declarations` is the body
/// of the only rule that matches it.
fn declared(declarations: &str) -> ComputedStyle {
    let css = format!("flex {{ {declarations} }}");
    let parsed = LightningCssAdapter::new()
        .parse_stylesheet(StyleSheetName::new("test").unwrap(), &css)
        .unwrap();
    let query = ElementQuery::new(ElementIdentity::new("flex", None, &[]), &[], None);
    parsed.resolve_style(&query, &InheritedStyle::default()).0
}
