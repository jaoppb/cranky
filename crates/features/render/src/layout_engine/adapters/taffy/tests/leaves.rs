//! Text leaves: measured size, padding around the glyphs, and the leaf's own font.
use super::support::{flex_children, flex_node, lay_out, root_path, text_leaf};
use crate::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use crate::layout_engine::domain::{BoxMargin, LayoutRoot};
use crate::layout_engine::ports::LayoutEnginePort;
use crate::styling::domain::ComputedStyle;
use crate::styling::domain::Side;
use crate::styling::domain::StyleWeight;
use cranky_canvas::ports::text::TextFont;
use cranky_canvas::ports::text::TextMeasurer;
use cranky_config::domain::{AxisMargins, BorderSize, FontFamily, FontSize, FontWeight};
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::{Position, Size};

#[test]
fn test_calculate_layout_styled_text() {
    let mut adapter = TaffyLayoutAdapter::new();

    let render_tree = lay_out(&mut adapter, text_leaf("hello", ComputedStyle::default()));
    assert_eq!(render_tree.rect().width(), 50);
    assert_eq!(render_tree.rect().height(), 20);
}

#[test]
fn test_leaf_padding_grows_the_box_instead_of_eating_the_glyph() {
    // Issue #9: `.day { padding: 4px 2px }` hugged the glyph because the
    // leaf's size was the bare glyph size, so border-box padding came
    // out of it. 5 glyphs * 10 + 2px each side, 20 + 4px each end.
    let mut style = ComputedStyle::default();
    style.set_padding(BoxMargin::new(
        AxisMargins::new(4.0, 4.0),
        AxisMargins::new(2.0, 2.0),
    ));
    let mut adapter = TaffyLayoutAdapter::new();

    let tree = lay_out(&mut adapter, text_leaf("hello", style));

    assert_eq!(tree.rect().width(), 54);
    assert_eq!(tree.rect().height(), 28);
}

/// A border takes room of its own around the padding, on a leaf and around a container's
/// children (#551).
#[test]
fn a_border_is_reserved_around_the_padding_and_the_content() {
    let mut style = ComputedStyle::default();
    for side in Side::ALL {
        style.set_border_width(side, BorderSize::new(3.0));
    }
    style.set_padding(BoxMargin::new(
        AxisMargins::new(4.0, 4.0),
        AxisMargins::new(2.0, 2.0),
    ));
    let mut adapter = TaffyLayoutAdapter::new();

    let leaf = lay_out(&mut adapter, text_leaf("hello", style.clone()));
    let root = flex_node(
        root_path(),
        vec![text_leaf("hello", ComputedStyle::default())],
        style,
    );
    let tree = lay_out(&mut TaffyLayoutAdapter::new(), root);

    assert_eq!((leaf.rect().width(), leaf.rect().height()), (60, 34));
    assert_eq!((tree.rect().width(), tree.rect().height()), (60, 34));
    let child = flex_children(tree)[0].rect();
    assert_eq!((child.x(), child.y()), (5, 7));
}

/// Sizes text from its font: ten pixels per character of the family name plus one per
/// character of text and the font weight wide, and the font size tall.
struct FontMeasurer;
impl TextMeasurer for FontMeasurer {
    fn measure(&mut self, text: &str, font: TextFont<'_>) -> Size {
        let family = font.family().map_or(0, |family| family.as_str().len());
        let weight = font
            .weight()
            .map_or(0, |weight| usize::from(weight.value()));
        let width = family
            .saturating_mul(10)
            .saturating_add(text.len())
            .saturating_add(weight);
        let height = font.size().map_or(0.0, FontSize::value);
        Size::new(
            u32::try_from(width).unwrap(),
            cranky_primitives::numeric::f32_to_u32(height),
        )
    }
}

#[test]
fn test_text_leaf_is_measured_in_its_own_font_family_size_and_weight() {
    let mut style = ComputedStyle::default();
    style.set_font_family(FontFamily::new("mono".to_string()));
    style.set_font_size(FontSize::new(17.0));
    style.set_font_weight(StyleWeight::Absolute(FontWeight::BOLD));
    let root = flex_node(
        root_path(),
        vec![text_leaf("abc", style)],
        ComputedStyle::default_for_flex(),
    );
    let mut adapter = TaffyLayoutAdapter::new();

    let tree = adapter
        .calculate_layout(
            LayoutRoot::new(root, Position::new(7, 3), SizeConstraint::none()),
            &mut FontMeasurer,
        )
        .unwrap();

    let children = flex_children(tree);
    let leaf = children[0].rect();
    assert_eq!((leaf.width(), leaf.height()), (743, 17));
    assert_eq!((leaf.x(), leaf.y()), (7, 3));
}
