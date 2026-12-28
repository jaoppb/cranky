//! A declaration's place in the cascade decides what wins, whether it is written as a literal,
//! an `em`/`rem` length or a `var()` reference, and it overrides only the sides it names.

use super::support::{parse, resolve};
use crate::layout_engine::domain::{BoxMargin, Gap};
use crate::styling::domain::Side;
use crate::styling::domain::{
    BoxSizing, ClassName, ComputedStyle, CssLength, ElementIdentity, ElementQuery, GridPlacement,
    InheritedStyle,
};
use cranky_config::domain::{BorderSize, FontSize};
use cranky_primitives::color::{Color, DrawingColor};

/// The style a `flex.item` gets from `css`.
fn item(css: &str) -> ComputedStyle {
    let sheet = parse("test", css);
    let class = ClassName::new("item").unwrap();
    let identity = ElementIdentity::new("flex", None, std::slice::from_ref(&class));
    resolve(sheet.as_ref(), &ElementQuery::new(identity, &[], None))
}

/// The style of `flex.item` when `lower` is declared by the less specific rule and `higher` by
/// the more specific one; the variables `--px`, `--em`, `--red` and `--big` are declared.
fn layered(lower: &str, higher: &str) -> ComputedStyle {
    item(&format!(
        "* {{ --px: 8px; --em: 2em; --red: #ff0000; --big: 20px; }} \
         .item {{ {lower} }} flex.item {{ {higher} }}"
    ))
}

/// `[top, right, bottom, left]` of `spacing`.
fn sides(spacing: Option<&BoxMargin>) -> [f64; 4] {
    let spacing = spacing.cloned().unwrap_or_default();
    [
        spacing.top(),
        spacing.right(),
        spacing.bottom(),
        spacing.left(),
    ]
}

fn padding(style: &ComputedStyle) -> [f64; 4] {
    sides(style.padding())
}

fn red() -> DrawingColor {
    DrawingColor::Solid(Color::rgb(255, 0, 0))
}

#[test]
fn test_concrete_longhand_beats_lower_var_longhand() {
    let style = layered("padding-left: var(--px);", "padding-left: 0;");
    assert_eq!(padding(&style), [0.0; 4]);
}

#[test]
fn test_var_longhand_beats_lower_concrete_longhand() {
    let style = layered("padding-left: 3px;", "padding-left: var(--px);");
    assert_eq!(padding(&style), [0.0, 0.0, 0.0, 8.0]);
}

#[test]
fn test_concrete_longhand_keeps_the_sides_of_a_lower_var_shorthand() {
    let style = layered("padding: var(--px);", "padding-left: 0;");
    assert_eq!(padding(&style), [8.0, 8.0, 8.0, 0.0]);
}

#[test]
fn test_concrete_shorthand_beats_lower_var_longhand() {
    let style = layered("padding-left: var(--px);", "padding: 2px;");
    assert_eq!(padding(&style), [2.0; 4]);
}

#[test]
fn test_var_shorthand_beats_lower_concrete_longhand() {
    let style = layered("padding-left: 3px;", "padding: var(--px);");
    assert_eq!(padding(&style), [8.0; 4]);
}

#[test]
fn test_two_var_longhands_in_one_rule_keep_both_sides() {
    let style = item(
        "* { --px: 8px; } .item { padding-left: var(--px); padding-right: var(--px); \
         margin-top: var(--px); margin-bottom: var(--px); }",
    );
    assert_eq!(padding(&style), [0.0, 8.0, 0.0, 8.0]);
    assert_eq!(sides(style.margin()), [8.0, 0.0, 8.0, 0.0]);
}

#[test]
fn test_concrete_longhand_keeps_the_sides_of_a_lower_concrete_shorthand() {
    let style = layered(
        "padding: 4px; margin: 6px;",
        "padding-left: 0; margin-top: 1px;",
    );
    assert_eq!(padding(&style), [4.0, 4.0, 4.0, 0.0]);
    assert_eq!(sides(style.margin()), [1.0, 6.0, 6.0, 6.0]);
}

#[test]
fn test_px_beats_lower_em() {
    let style = layered("padding: 1em; width: 2em;", "padding-left: 0; width: 5px;");
    assert_eq!(padding(&style), [14.0, 14.0, 14.0, 0.0]);
    assert_eq!(style.width(), Some(CssLength::Pixels(5.0)));
}

#[test]
fn test_em_beats_lower_px() {
    let style = layered("width: 5px;", "width: 2em;");
    assert_eq!(style.width(), Some(CssLength::Pixels(28.0)));
}

#[test]
fn test_var_beats_lower_em() {
    let style = layered("padding-left: 2em;", "padding-left: var(--px);");
    assert_eq!(padding(&style), [0.0, 0.0, 0.0, 8.0]);
}

#[test]
fn test_em_beats_lower_var() {
    let style = layered("padding-left: var(--px);", "padding-left: 1em;");
    assert_eq!(padding(&style), [0.0, 0.0, 0.0, 14.0]);
}

#[test]
fn test_em_uses_a_font_size_declared_through_var() {
    let style = item("* { --big: 20px; } .item { font-size: var(--big); padding-left: 2em; }");
    assert_eq!(style.font_size().map(FontSize::value), Some(20.0));
    assert_eq!(padding(&style), [0.0, 0.0, 0.0, 40.0]);
}

#[test]
fn test_em_and_rem_through_var_resolve_like_literals() {
    let style = item(
        "* { --em: 2em; --rem: 1rem; --scale: 1.5em; } \
         .item { font-size: var(--scale); padding-left: var(--em); width: var(--rem); }",
    );
    // 1.5 of the default 14, then 2em of that; rem stays on the root's 14.
    assert_eq!(style.font_size().map(FontSize::value), Some(21.0));
    assert_eq!(padding(&style), [0.0, 0.0, 0.0, 42.0]);
    assert_eq!(style.width(), Some(CssLength::Pixels(14.0)));
}

#[test]
fn test_unresolved_var_unsets_every_side_it_names() {
    let style = layered(
        "padding: 4px; margin: 6px;",
        "padding: var(--typo); margin-left: var(--typo);",
    );
    assert_eq!(padding(&style), [0.0; 4]);
    assert_eq!(sides(style.margin()), [6.0, 6.0, 6.0, 0.0]);
}

#[test]
fn test_var_that_is_invalid_for_the_property_unsets_it() {
    let style = layered(
        "width: 5px; padding-left: 3px;",
        "width: var(--red); padding-left: var(--red);",
    );
    assert_eq!(style.width(), None);
    assert_eq!(padding(&style), [0.0; 4]);
}

#[test]
fn test_one_unresolved_var_among_several_fails_the_whole_declaration() {
    let style = layered(
        "padding: 4px; flex: 2 0 0%;",
        "padding: var(--typo) 1px; flex: var(--typo);",
    );
    assert_eq!(padding(&style), [0.0; 4]);
    assert!(style.flex_grow().is_none());
}

#[test]
fn test_unresolved_var_resets_other_properties_too() {
    let style = layered(
        "background-color: #ff0000; border: 2px solid #ff0000; gap: 4px; opacity: 0.5;",
        "background-color: var(--typo); border: var(--typo); gap: var(--typo); opacity: var(--typo);",
    );
    assert_eq!(style.background(), None);
    assert_eq!(style.border_color(Side::Top), None);
    assert_eq!(style.border_width(Side::Top).map(BorderSize::value), None);
    assert_eq!(style.gap().map(Gap::value), None);
    assert!(style.opacity().is_none());
}

#[test]
fn test_unresolved_var_on_an_inherited_property_takes_the_parent_value() {
    let sheet = parse(
        "test",
        "flex { color: #ff0000; font-size: 20px; } \
         text { color: #00ff00; font-size: 8px; } \
         flex > text { color: var(--typo); font-size: var(--typo); }",
    );
    let parent = ElementQuery::new(ElementIdentity::new("flex", None, &[]), &[], None);
    let (_, inherited) = sheet.resolve_style(&parent, &InheritedStyle::default());
    let text = ElementIdentity::new("text", None, &[]);
    let child = ElementQuery::new(text, &[], Some(&parent));
    let (style, _) = sheet.resolve_style(&child, &inherited);
    assert_eq!(style.color(), Some(&red()));
    assert_eq!(style.font_size().map(FontSize::value), Some(20.0));
}

#[test]
fn test_border_var_keeps_beside_a_higher_border_image_source() {
    let style = layered(
        "border: 2px solid var(--red);",
        "border-image-source: var(--typo);",
    );
    // A failed gradient only drops the gradient: the border keeps its colour.
    assert_eq!(style.border_color(Side::Top), Some(&red()));
    assert_eq!(
        style.border_width(Side::Top).map(BorderSize::value),
        Some(2.0)
    );
}

#[test]
fn test_higher_border_beats_a_lower_var_gradient() {
    let style = item(
        "* { --ring: linear-gradient(45deg, #000000, #ffffff); } \
         .item { border-image-source: var(--ring); } flex.item { border: 1px solid #ff0000; }",
    );
    assert_eq!(style.border_color(Side::Top), Some(&red()));
}

#[test]
fn test_source_order_decides_inside_one_rule() {
    let style = item("* { --px: 8px; } .item { padding-left: var(--px); padding-left: 0; }");
    assert_eq!(padding(&style), [0.0; 4]);
    let style = item(".item { font-size: 2em; font-size: 10px; width: 1em; width: 3px; }");
    assert_eq!(style.font_size().map(FontSize::value), Some(10.0));
    assert_eq!(style.width(), Some(CssLength::Pixels(3.0)));
}

#[test]
fn test_grid_line_longhand_keeps_the_other_end() {
    let style = layered(
        "--line: 2 / 4; grid-column: var(--line); grid-row: 1 / 3;",
        "grid-column-start: 3; grid-row-end: var(--typo);",
    );
    let column = style.grid_column().copied().unwrap();
    assert_eq!(column.start(), GridPlacement::Line(3));
    assert_eq!(column.end(), GridPlacement::Line(4));
    let row = style.grid_row().copied().unwrap();
    assert_eq!(row.start(), GridPlacement::Line(1));
    assert_eq!(row.end(), GridPlacement::Auto);
}

#[test]
fn test_var_reaches_object_fit() {
    let style = item("* { --fit: cover; } .item { object-fit: var(--fit); }");
    assert!(style.object_fit().is_some());
}

/// Every property the renderer reads, each with a value it honours.
const SUPPORTED: &[(&str, &str)] = &[
    ("accent-color", "#123456"),
    ("align-content", "center"),
    ("align-items", "center"),
    ("align-self", "flex-end"),
    ("background", "linear-gradient(45deg, #000000, #ffffff)"),
    ("background-color", "#ff0000"),
    ("border", "2px solid #ff0000"),
    ("border-color", "#ff0000"),
    (
        "border-image-source",
        "linear-gradient(45deg, #000000, #ffffff)",
    ),
    ("border-radius", "4px"),
    ("border-width", "3px"),
    ("color", "#ff0000"),
    ("column-gap", "4px"),
    ("display", "none"),
    ("flex", "2 0 10px"),
    ("flex-basis", "50%"),
    ("flex-direction", "column"),
    ("flex-grow", "2"),
    ("flex-shrink", "0"),
    ("font-family", "\"Fira Code\""),
    ("font-size", "large"),
    ("gap", "4px 6px"),
    ("grid-auto-columns", "1fr"),
    ("grid-auto-flow", "column dense"),
    ("grid-auto-rows", "10px"),
    ("grid-column", "2 / 4"),
    ("grid-column-end", "span 2"),
    ("grid-row", "1 / 3"),
    ("grid-row-start", "2"),
    ("grid-template-columns", "repeat(2, 1fr)"),
    ("grid-template-rows", "minmax(10px, 1fr) auto"),
    ("height", "calc(100% - 4px)"),
    ("justify-content", "space-between"),
    ("justify-items", "center"),
    ("justify-self", "end"),
    ("margin", "1px 2px 3px 4px"),
    ("max-height", "10em"),
    ("max-width", "80%"),
    ("min-height", "2rem"),
    ("min-width", "auto"),
    ("object-fit", "cover"),
    ("opacity", "0.5"),
    ("padding", "1px 2px"),
    ("position", "absolute"),
    ("row-gap", "4px"),
    ("text-align", "center"),
    ("width", "12px"),
];

#[test]
fn test_every_property_reads_the_same_through_var_as_written() {
    for (property, value) in SUPPORTED {
        let written = item(&format!(".item {{ {property}: {value}; }}"));
        let substituted = item(&format!(
            "* {{ --value: {value}; }} .item {{ {property}: var(--value); }}"
        ));
        assert_ne!(written, ComputedStyle::default(), "{property}: {value}");
        assert_eq!(substituted, written, "{property}: {value}");
    }
}

#[test]
fn test_every_property_is_unset_by_an_unresolved_var() {
    let inherited = [
        "accent-color",
        "color",
        "font-family",
        "font-size",
        "text-align",
    ];
    for (property, value) in SUPPORTED {
        // A failed `border-image` leaves the border colour it painted over.
        if *property == "border-image-source" || inherited.contains(property) {
            continue;
        }
        let style = item(&format!(
            ".item {{ {property}: {value}; }} flex.item {{ {property}: var(--typo); }}"
        ));
        let cleared = style == ComputedStyle::default() || is_auto_line(&style);
        assert!(cleared, "{property}: {style:?}");
    }
}

/// A style whose only declaration is a grid line put back to `auto`, as no line at all.
fn is_auto_line(style: &ComputedStyle) -> bool {
    let auto = |line: Option<&crate::styling::domain::GridLinePlacement>| {
        line.is_none_or(|line| {
            line.start() == GridPlacement::Auto && line.end() == GridPlacement::Auto
        })
    };
    let mut rest = style.clone();
    rest.grid_column = None;
    rest.grid_row = None;
    rest == ComputedStyle::default() && auto(style.grid_column()) && auto(style.grid_row())
}

#[test]
fn test_css_wide_keyword_beats_a_lower_value() {
    let style = layered(
        "color: #ff0000; accent-color: #123456; text-align: center;",
        "color: initial; accent-color: inherit; text-align: initial;",
    );
    assert_eq!(style, ComputedStyle::default());
}

/// The width of each side of `style`, top first and clockwise.
fn border_widths(style: &ComputedStyle) -> [Option<f32>; 4] {
    Side::ALL.map(|side| style.border_width(side).map(BorderSize::value))
}

#[test]
fn test_a_side_overrides_that_side_of_the_shorthand_alone() {
    let style = layered(
        "border: 1px solid #000000;",
        "border-bottom: 2em solid var(--red);",
    );
    assert_eq!(
        border_widths(&style),
        [Some(1.0), Some(1.0), Some(28.0), Some(1.0)]
    );
    assert_eq!(style.border_color(Side::Bottom), Some(&red()));
    assert_ne!(style.border_color(Side::Top), Some(&red()));
}

#[test]
fn test_a_side_color_can_change_while_its_width_stays() {
    let style = layered(
        "border-bottom: 2px solid transparent;",
        "border-bottom-color: var(--red);",
    );
    assert_eq!(border_widths(&style), [None, None, Some(2.0), None]);
    assert_eq!(style.border_color(Side::Bottom), Some(&red()));
}

#[test]
fn test_a_transparent_border_keeps_its_width() {
    let style = item(".item { border-left: 2px solid transparent; }");
    assert_eq!(
        style.border_color(Side::Left),
        Some(&DrawingColor::Solid(Color::rgb(0, 0, 0).with_alpha(0)))
    );
    assert_eq!(border_widths(&style), [None, None, None, Some(2.0)]);
}

#[test]
fn test_an_unresolved_var_on_a_side_unsets_that_side_alone() {
    let style = layered(
        "border: 2px solid #ff0000;",
        "border-bottom: var(--typo); border-left-color: var(--typo); \
         border-top-width: var(--typo);",
    );
    assert_eq!(border_widths(&style), [None, Some(2.0), None, Some(2.0)]);
    assert_eq!(
        Side::ALL.map(|side| style.border_color(side).is_some()),
        [true, true, false, false]
    );
}

#[test]
fn test_box_sizing_follows_the_cascade_and_an_unresolved_var_unsets_it() {
    let style = layered("box-sizing: content-box;", "color: #ff0000;");
    assert_eq!(style.box_sizing(), Some(BoxSizing::ContentBox));
    let style = layered("box-sizing: content-box;", "box-sizing: border-box;");
    assert_eq!(style.box_sizing(), Some(BoxSizing::BorderBox));
    let style = layered("box-sizing: content-box;", "box-sizing: var(--typo);");
    assert_eq!(style.box_sizing(), None);
}
