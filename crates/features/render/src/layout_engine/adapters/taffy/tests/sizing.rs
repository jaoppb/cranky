//! The taffy style a styled node is laid out with: its size bounds, flex item properties and
//! gaps, and the size an embedded module reports.
use super::style::{px, rect, taffy_style};
use crate::layout_engine::domain::{AlignItems, Gap, NodePath, StyledNode, SurfaceSpace};
use crate::styling::domain::{ComputedStyle, FlexGrow, FlexShrink};
use cranky_primitives::{ModuleKey, ModuleName, ModuleOptions};
use taffy::style::{Dimension, LengthPercentage, LengthPercentageAuto};

#[test]
fn a_node_takes_its_size_and_its_bounds() {
    let mut style = ComputedStyle::default();
    style.set_width(px(31.0));
    style.set_height(px(32.0));
    style.set_min_width(px(33.0));
    style.set_max_width(px(34.0));
    style.set_min_height(px(35.0));
    style.set_max_height(px(36.0));
    let taffy = taffy_style(&rect(style));

    assert_eq!(
        (taffy.size.width, taffy.size.height),
        (Dimension::length(31.0), Dimension::length(32.0))
    );
    let bound = LengthPercentageAuto::length;
    assert_eq!(
        [taffy.min_size, taffy.max_size].map(|size| (size.width, size.height)),
        [(bound(33.0), bound(35.0)), (bound(34.0), bound(36.0))]
    );
}

#[test]
fn a_flex_item_takes_its_grow_shrink_basis_and_self_alignment() {
    let mut style = ComputedStyle::default();
    style.set_flex_grow(FlexGrow::new(2.0).unwrap());
    style.set_flex_shrink(FlexShrink::new(0.5).unwrap());
    style.set_flex_basis(px(30.0));
    style.set_align_self(AlignItems::Center);
    let taffy = taffy_style(&rect(style));

    assert_eq!((taffy.flex_grow, taffy.flex_shrink), (2.0, 0.5));
    assert_eq!(taffy.flex_basis, Dimension::length(30.0));
    assert_eq!(taffy.align_self, Some(AlignItems::Center.into()));
}

/// Each axis takes its own gap over the shorthand, and no gap at all is zero.
#[test]
fn each_gap_axis_takes_its_own_gap_else_the_shorthand() {
    let gaps = |own: fn(&mut ComputedStyle, Gap)| {
        let mut style = ComputedStyle::default();
        style.set_gap(Gap::new(6.0));
        own(&mut style, Gap::new(4.0));
        let gap = taffy_style(&rect(style)).gap;
        (gap.width, gap.height)
    };
    let length = LengthPercentage::length;
    assert_eq!(
        gaps(ComputedStyle::set_column_gap),
        (length(4.0), length(6.0))
    );
    assert_eq!(gaps(ComputedStyle::set_row_gap), (length(6.0), length(4.0)));
    let none = taffy_style(&rect(ComputedStyle::default())).gap;
    assert_eq!((none.width, none.height), (length(0.0), length(0.0)));
}

/// A module embedded with `style`.
fn module(style: ComputedStyle) -> StyledNode {
    StyledNode::Module {
        path: NodePath::root_in(SurfaceSpace::Bar),
        node_key: None,
        key: ModuleKey::from_name(cranky_primitives::BarName::main(), ModuleName::new("clock")),
        options: ModuleOptions::default(),
        style,
        on_click: None,
        on_hover: None,
        tooltip: None,
        popup: None,
        panel: None,
    }
}

/// An embedded module is sized to what it reported (150x28) on each axis its style leaves
/// unset.
#[test]
fn an_embedded_module_takes_its_reported_size_where_its_style_sets_none() {
    let size_with = |change: fn(&mut ComputedStyle)| {
        let mut style = ComputedStyle::default();
        change(&mut style);
        let size = taffy_style(&module(style)).size;
        (size.width, size.height)
    };
    let length = Dimension::length;
    let wide = size_with(|style| style.set_width(px(80.0)));
    assert_eq!(wide, (length(80.0), length(28.0)));
    let tall = size_with(|style| style.set_height(px(40.0)));
    assert_eq!(tall, (length(150.0), length(40.0)));
}
