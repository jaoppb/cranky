//! Wrapping text leaves: measured at the width layout gives them.
use super::support::{
    container, flex_children, flex_node, pinned_width, root_path, text_child, text_node, unpinned,
};
use crate::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use crate::layout_engine::domain::{
    BoxMargin, FlexDirection, LayoutRoot, NodePath, RenderNode, StyledNode, SurfaceSpace,
};
use crate::layout_engine::ports::LayoutEnginePort;
use crate::styling::domain::{BoxSizing, ComputedStyle, CssLength, WhiteSpace};
use cranky_canvas::ports::text::{TextFont, TextMeasurer, WrappedText};
use cranky_config::domain::AxisMargins;
use cranky_primitives::geometry::Size;

/// Ten pixels a character and twenty a line, broken at any character.
struct Columns;

impl TextMeasurer for Columns {
    fn measure(&mut self, text: &str, _font: TextFont<'_>) -> Size {
        let widest = text.lines().map(str::len).max().unwrap_or(0);
        sized(widest, text.lines().count())
    }

    fn measure_wrapped(&mut self, text: WrappedText<'_>, width: Option<u32>) -> Size {
        let columns = width.map_or(usize::MAX, |width| {
            usize::try_from(width / 10).unwrap().max(1)
        });
        let widest = text.text().lines().map(str::len).max().unwrap_or(0);
        let lines = text
            .text()
            .lines()
            .map(|line| line.len().div_ceil(columns).max(1))
            .sum();
        sized(widest.min(columns), lines)
    }
}

fn sized(columns: usize, lines: usize) -> Size {
    Size::new(
        u32::try_from(columns.saturating_mul(10)).unwrap(),
        u32::try_from(lines.saturating_mul(20)).unwrap(),
    )
}

const LONG: &str = "abcdefghijklmnopqrstuvwxyzabcd";

fn wrapping() -> ComputedStyle {
    let mut style = ComputedStyle::default();
    style.set_white_space(WhiteSpace::PreWrap);
    style
}

fn column(width: Option<CssLength>) -> ComputedStyle {
    let mut style = ComputedStyle::default();
    style.set_flex_direction(FlexDirection::Column);
    if let Some(width) = width {
        style.set_width(width);
    }
    style
}

fn wrapping_child(index: usize, text: &str) -> StyledNode {
    let path = NodePath::new(SurfaceSpace::Bar, vec![index]);
    text_node(path, text, wrapping())
}

/// A column holding one wrapping text, over a plain one.
fn card(width: Option<CssLength>) -> StyledNode {
    let children = vec![wrapping_child(0, LONG), text_child(1, "end")];
    flex_node(root_path(), children, column(width))
}

fn lay_out(adapter: &mut TaffyLayoutAdapter, root: LayoutRoot) -> RenderNode {
    adapter.calculate_layout(root, &mut Columns).unwrap()
}

/// The sizes of the root's children.
fn sizes(tree: RenderNode) -> Vec<Size> {
    flex_children(tree)
        .iter()
        .map(|child| *child.rect().size())
        .collect()
}

#[test]
fn a_wrapping_text_is_as_tall_as_its_lines_at_its_box_width() {
    let mut adapter = TaffyLayoutAdapter::new();
    let tree = lay_out(&mut adapter, unpinned(card(Some(CssLength::Pixels(100.0)))));

    assert_eq!(tree.rect().size().height(), 80);
    assert_eq!(sizes(tree), [Size::new(100, 60), Size::new(30, 20)]);
}

#[test]
fn a_width_that_changes_between_two_layouts_wraps_again() {
    let mut adapter = TaffyLayoutAdapter::new();
    for (width, height) in [(100.0, 60), (150.0, 40), (100.0, 60), (300.0, 20)] {
        let tree = lay_out(&mut adapter, unpinned(card(Some(CssLength::Pixels(width)))));

        assert_eq!(sizes(tree)[0].height(), height, "{width}");
    }
}

#[test]
fn a_change_of_text_is_measured_again() {
    let mut adapter = TaffyLayoutAdapter::new();
    let narrow = column(Some(CssLength::Pixels(100.0)));
    for (text, height) in [(LONG, 60), ("short", 20), ("a\nb\nc\nd", 80)] {
        let root = flex_node(root_path(), vec![wrapping_child(0, text)], narrow.clone());
        let tree = lay_out(&mut adapter, unpinned(root));

        assert_eq!(sizes(tree)[0].height(), height, "{text}");
    }
}

#[test]
fn with_no_bound_on_the_width_the_text_stays_on_its_own_lines() {
    let mut adapter = TaffyLayoutAdapter::new();
    let tree = lay_out(&mut adapter, unpinned(card(None)));

    assert_eq!(sizes(tree)[0], Size::new(300, 20));
}

#[test]
fn a_max_width_and_a_sibling_taking_room_both_wrap_it() {
    let mut bounded = column(None);
    bounded.set_max_width(CssLength::Pixels(150.0));
    let mut own = wrapping();
    own.set_max_width(CssLength::Pixels(150.0));
    let path = NodePath::new(SurfaceSpace::Bar, vec![0]);
    let on_root = flex_node(root_path(), vec![wrapping_child(0, LONG)], bounded);
    let on_text = flex_node(root_path(), vec![text_node(path, LONG, own)], column(None));
    for root in [on_root, on_text] {
        let mut adapter = TaffyLayoutAdapter::new();
        let tree = lay_out(&mut adapter, unpinned(root));
        assert_eq!(sizes(tree)[0], Size::new(150, 40));
    }

    let row = container(vec![text_child(0, "label"), wrapping_child(1, LONG)]);
    let mut adapter = TaffyLayoutAdapter::new();
    let tree = lay_out(&mut adapter, pinned_width(row, 150));
    let found = sizes(tree);
    assert_eq!(found[0].width().saturating_add(found[1].width()), 150);
    assert_eq!(found[1].height(), 60);
}

#[test]
fn a_text_that_does_not_wrap_overflows_as_before() {
    let mut adapter = TaffyLayoutAdapter::new();
    let root = flex_node(
        root_path(),
        vec![text_child(0, LONG)],
        column(Some(CssLength::Pixels(100.0))),
    );
    let tree = lay_out(&mut adapter, unpinned(root));

    assert_eq!(sizes(tree)[0], Size::new(300, 20));
}

/// What an embedding module reads is the height at the width it gave, next to the module's own
/// width.
#[test]
fn a_pinned_width_reports_the_height_of_the_wrapped_lines() {
    let mut adapter = TaffyLayoutAdapter::new();
    lay_out(&mut adapter, pinned_width(card(None), 100));

    assert_eq!(adapter.intrinsic_size(), Some(Size::new(300, 80)));
}

#[test]
fn a_box_rounded_wider_than_it_was_measured_is_no_taller_than_its_lines() {
    let mut adapter = TaffyLayoutAdapter::new();
    let mut half = wrapping();
    half.set_width(CssLength::Percent(50.0));
    let path = NodePath::new(SurfaceSpace::Bar, vec![0]);
    // 50% of 299 is 149.5: measured in 149 pixels, drawn in 150, where 30 characters are two
    // lines rather than three.
    let child = text_node(path, LONG, half);
    let root = flex_node(
        root_path(),
        vec![child],
        column(Some(CssLength::Pixels(299.0))),
    );
    let tree = lay_out(&mut adapter, unpinned(root));
    let found = sizes(tree)[0];

    let columns = usize::try_from(found.width().div_euclid(10)).unwrap();
    let lines = u32::try_from(LONG.len().div_ceil(columns)).unwrap();
    assert_eq!(found.height(), lines.saturating_mul(20));
}

/// A wrapping text declaring no height is sized by its lines, and its padding is added once
/// under either `box-sizing`.
#[test]
fn a_content_box_wrapping_text_is_as_tall_as_its_lines_and_padding() {
    let tall = |sizing| {
        let mut style = wrapping();
        style.set_box_sizing(sizing);
        style.set_padding(BoxMargin::new(
            AxisMargins::new(5.0, 5.0),
            AxisMargins::new(0.0, 0.0),
        ));
        let path = NodePath::new(SurfaceSpace::Bar, vec![0]);
        let text = text_node(path, LONG, style);
        let width = column(Some(CssLength::Pixels(100.0)));
        let root = flex_node(root_path(), vec![text], width);
        let tree = lay_out(&mut TaffyLayoutAdapter::new(), unpinned(root));
        sizes(tree)[0].height()
    };

    assert_eq!(tall(BoxSizing::BorderBox), 70);
    assert_eq!(tall(BoxSizing::ContentBox), 70);
}
