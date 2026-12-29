//! One-sided borders and `box-sizing`: what a declared size covers, and the sizes the layout
//! pass writes itself (measured leaves, embedded modules, pinned roots).
use super::support::{
    flex_children, flex_node, lay_out, lay_out_root, module_node, root_path, text_leaf,
};
use crate::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use crate::layout_engine::domain::{BoxMargin, GrowthAxis, LayoutRoot};
use crate::styling::domain::{BoxSizing, ComputedStyle, CssLength, Side};
use cranky_config::domain::{AxisMargins, BorderSize};
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::Position;

/// A style with a 2px bottom border and 3px of padding, sized as `sizing` says.
fn underlined(sizing: BoxSizing) -> ComputedStyle {
    let mut style = ComputedStyle::default();
    style.set_box_sizing(sizing);
    style.set_border_width(Side::Bottom, BorderSize::new(2.0));
    style.set_padding(BoxMargin::new(
        AxisMargins::new(3.0, 3.0),
        AxisMargins::new(3.0, 3.0),
    ));
    style
}

/// `underlined` with a declared size of 100 by 30.
fn sized(sizing: BoxSizing) -> ComputedStyle {
    let mut style = underlined(sizing);
    style.set_width(CssLength::Pixels(100.0));
    style.set_height(CssLength::Pixels(30.0));
    style
}

/// The outer size of a tree of `node` and where its first child starts.
fn boxes(style: ComputedStyle) -> ((u32, u32), (i32, i32)) {
    let child = text_leaf("hi", ComputedStyle::default());
    let tree = lay_out(
        &mut TaffyLayoutAdapter::new(),
        flex_node(root_path(), vec![child], style),
    );
    let outer = (tree.rect().width(), tree.rect().height());
    let first = flex_children(tree)[0].rect();
    (outer, (first.x(), first.y()))
}

#[test]
fn a_one_sided_border_takes_room_on_that_side_only() {
    let mut style = ComputedStyle::default();
    style.set_border_width(Side::Left, BorderSize::new(4.0));
    style.set_border_width(Side::Bottom, BorderSize::new(2.0));

    assert_eq!(boxes(style), ((24, 22), (4, 0)));
}

#[test]
fn a_declared_size_covers_the_border_unless_the_box_is_content_box() {
    let (border_box, inside) = boxes(sized(BoxSizing::BorderBox));
    let (content_box, content) = boxes(sized(BoxSizing::ContentBox));

    assert_eq!(border_box, (100, 30));
    assert_eq!(content_box, (106, 38));
    assert_eq!((inside, content), ((3, 3), (3, 3)));
}

#[test]
fn a_measured_text_is_the_same_box_under_either_sizing() {
    let measured = |sizing| {
        let leaf = text_leaf("hello", underlined(sizing));
        let tree = lay_out(&mut TaffyLayoutAdapter::new(), leaf);
        (tree.rect().width(), tree.rect().height())
    };

    assert_eq!(measured(BoxSizing::BorderBox), (56, 28));
    assert_eq!(measured(BoxSizing::ContentBox), (56, 28));
}

#[test]
fn an_embedded_module_keeps_its_reported_size_under_content_box() {
    let node = module_node(root_path(), "workspace", underlined(BoxSizing::ContentBox));

    let tree = lay_out(&mut TaffyLayoutAdapter::new(), node);

    assert_eq!((tree.rect().width(), tree.rect().height()), (150, 28));
}

#[test]
fn a_pinned_root_fills_its_host_box_under_content_box() {
    let root = LayoutRoot::new(
        flex_node(root_path(), Vec::new(), sized(BoxSizing::ContentBox)),
        Position::new(0, 0),
        SizeConstraint::new(Some(200), Some(40)),
    );

    let tree = lay_out_root(&mut TaffyLayoutAdapter::new(), root);

    assert_eq!((tree.rect().width(), tree.rect().height()), (200, 40));
}

#[test]
fn a_growing_root_takes_its_pin_as_its_declared_size_on_that_axis_alone() {
    let laid_out = |sizing| {
        let root = LayoutRoot::new(
            flex_node(root_path(), Vec::new(), underlined(sizing)),
            Position::new(0, 0),
            SizeConstraint::new(Some(200), Some(40)),
        )
        .growing(GrowthAxis::Height);
        let tree = lay_out_root(&mut TaffyLayoutAdapter::new(), root);
        let size = (tree.rect().width(), tree.rect().height());
        (size, tree.overhang(GrowthAxis::Height))
    };

    assert_eq!(laid_out(BoxSizing::ContentBox), ((200, 48), 8));
    assert_eq!(laid_out(BoxSizing::BorderBox), ((200, 40), 0));
}
