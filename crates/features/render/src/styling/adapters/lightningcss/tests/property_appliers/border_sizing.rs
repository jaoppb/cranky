use super::applied;
use crate::styling::adapters::lightningcss::properties::box_model::{
    apply_border_properties, apply_sizing_properties,
};
use crate::styling::domain::Side;
use crate::styling::domain::{BoxSizing, ComputedStyle, CssLength};
use cranky_config::domain::{BorderRadius, BorderSize};
use cranky_primitives::color::{Color, DrawingColor};

fn solid(red: u8, green: u8, blue: u8) -> DrawingColor {
    DrawingColor::Solid(Color::rgb(red, green, blue))
}

/// The width of each side, top first and clockwise.
fn widths(style: &ComputedStyle) -> [Option<f32>; 4] {
    Side::ALL.map(|side| style.border_width(side).map(BorderSize::value))
}

#[test]
fn border_shorthand_sets_size_and_colour() {
    let (style, handled) = applied(apply_border_properties, "border: 3px solid #010203;");
    assert_eq!(handled, [true]);
    assert_eq!(style.border_width(Side::Top), Some(BorderSize::new(3.0)));
    assert_eq!(style.border_color(Side::Top), Some(&solid(1, 2, 3)));
}

#[test]
fn border_shorthand_without_a_convertible_colour_keeps_only_the_size() {
    let (style, handled) = applied(apply_border_properties, "border: 2px solid currentColor;");
    assert_eq!(handled, [true]);
    assert_eq!(style.border_width(Side::Top), Some(BorderSize::new(2.0)));
    assert_eq!(style.border_color(Side::Top), None);
}

#[test]
fn border_radius_takes_the_top_left_corner() {
    let (style, handled) = applied(apply_border_properties, "border-radius: 5px 9px 11px 13px;");
    assert_eq!(handled, [true]);
    assert_eq!(style.border_radius(), Some(BorderRadius::new(5.0)));
    assert_eq!(style.border_width(Side::Top), None);
}

#[test]
fn border_width_gives_each_side_its_value() {
    let (style, handled) = applied(apply_border_properties, "border-width: 1px 2px 3px 4px;");
    assert_eq!(handled, [true]);
    assert_eq!(widths(&style), [1.0, 2.0, 3.0, 4.0].map(Some));
    assert_eq!(style.border_radius(), None);
}

#[test]
fn border_color_gives_each_side_its_value() {
    let (style, handled) = applied(apply_border_properties, "border-color: #040506 #070809;");
    assert_eq!(handled, [true]);
    let (across, down) = (solid(4, 5, 6), solid(7, 8, 9));
    assert_eq!(
        Side::ALL.map(|side| style.border_color(side)),
        [Some(&across), Some(&down), Some(&across), Some(&down)]
    );
}

#[test]
fn each_side_shorthand_sets_that_side_alone() {
    let names = ["top", "right", "bottom", "left"];
    for (name, named) in names.into_iter().zip(Side::ALL) {
        let css = format!("border-{name}: 2px solid #010203;");
        let (style, handled) = applied(apply_border_properties, &css);
        assert_eq!(handled, [true]);
        for side in Side::ALL {
            let set = side == named;
            let width = set.then(|| BorderSize::new(2.0));
            assert_eq!(style.border_width(side), width, "{name} {side:?}");
            assert_eq!(style.border_color(side).is_some(), set, "{name} {side:?}");
        }
    }
}

#[test]
fn each_side_longhand_sets_one_value_of_one_side() {
    let (style, handled) = applied(
        apply_border_properties,
        "border-top-width: 1px; border-right-width: 2px; border-bottom-width: 3px; \
         border-left-width: 4px; border-top-color: #010101; border-right-color: #020202; \
         border-bottom-color: #030303; border-left-color: #040404;",
    );
    assert_eq!(handled, [true; 8]);
    assert_eq!(widths(&style), [1.0, 2.0, 3.0, 4.0].map(Some));
    let gray = [1, 2, 3, 4].map(|level| solid(level, level, level));
    assert_eq!(
        Side::ALL.map(|side| style.border_color(side).cloned()),
        gray.map(Some)
    );
}

#[test]
fn box_sizing_takes_both_keywords() {
    for (keyword, sizing) in [
        ("content-box", BoxSizing::ContentBox),
        ("border-box", BoxSizing::BorderBox),
    ] {
        let (style, handled) = applied(apply_border_properties, &format!("box-sizing: {keyword};"));
        assert_eq!(handled, [true]);
        assert_eq!(style.box_sizing(), Some(sizing));
    }
}

#[test]
fn border_color_that_does_not_convert_is_handled_but_not_set() {
    let (style, handled) = applied(apply_border_properties, "border-color: currentColor;");
    assert_eq!(handled, [true]);
    assert_eq!(style.border_color(Side::Top), None);
}

#[test]
fn border_image_source_gradient_becomes_the_border_colour() {
    let (style, handled) = applied(
        apply_border_properties,
        "border-image-source: linear-gradient(90deg, #010203, #040506);",
    );
    assert_eq!(handled, [true]);
    assert_eq!(
        style.border_color(Side::Top),
        Some(&DrawingColor::Gradient(
            vec![Color::rgb(1, 2, 3), Color::rgb(4, 5, 6)],
            90.0
        ))
    );
}

#[test]
fn border_image_shorthand_uses_only_its_gradient_source() {
    let (style, handled) = applied(
        apply_border_properties,
        "border-image: linear-gradient(30deg, #070809, #0a0b0c) 1;",
    );
    assert_eq!(handled, [true]);
    assert_eq!(
        style.border_color(Side::Top),
        Some(&DrawingColor::Gradient(
            vec![Color::rgb(7, 8, 9), Color::rgb(10, 11, 12)],
            30.0
        ))
    );
}

#[test]
fn border_images_without_a_gradient_are_handled_but_not_set() {
    let (style, handled) = applied(
        apply_border_properties,
        "border-image-source: none; border-image: url(edge.png) 2;",
    );
    assert_eq!(handled, [true, true]);
    assert_eq!(style.border_color(Side::Top), None);
}

#[test]
fn border_applier_declines_other_properties() {
    let (_, handled) = applied(
        apply_border_properties,
        "color: #010203; width: 4px; padding: 1px; border-style: solid;",
    );
    assert_eq!(handled, [false, false, false, false]);
}

#[test]
fn each_sizing_property_is_handled_into_its_own_field() {
    let (style, handled) = applied(
        apply_sizing_properties,
        "width: 11px; height: 12%; min-width: 13px; max-width: 14px; \
         min-height: 15px; max-height: 16px;",
    );
    assert_eq!(handled, [true; 6]);
    assert_eq!(style.width(), Some(CssLength::Pixels(11.0)));
    assert_eq!(style.height(), Some(CssLength::Percent(12.0)));
    assert_eq!(style.min_width(), Some(CssLength::Pixels(13.0)));
    assert_eq!(style.max_width(), Some(CssLength::Pixels(14.0)));
    assert_eq!(style.min_height(), Some(CssLength::Pixels(15.0)));
    assert_eq!(style.max_height(), Some(CssLength::Pixels(16.0)));
}

#[test]
fn sizing_values_without_a_length_are_handled_but_not_set() {
    let (style, handled) = applied(
        apply_sizing_properties,
        "max-width: none; max-height: none;",
    );
    assert_eq!(handled, [true, true]);
    assert_eq!(style.max_width(), None);
    assert_eq!(style.max_height(), None);
}

#[test]
fn sizing_auto_is_kept_on_every_axis() {
    let (style, _) = applied(
        apply_sizing_properties,
        "width: auto; min-width: auto; min-height: auto;",
    );
    assert_eq!(style.width(), Some(CssLength::Auto));
    assert_eq!(style.min_width(), Some(CssLength::Auto));
    assert_eq!(style.min_height(), Some(CssLength::Auto));
}

#[test]
fn sizing_applier_declines_other_properties() {
    let (_, handled) = applied(
        apply_sizing_properties,
        "border-width: 1px; flex-basis: 3px;",
    );
    assert_eq!(handled, [false, false]);
}
