//! Clipping and scroll boxes, from a sheet through layout to paint, hits and embedded modules.
use crate::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use crate::layout_engine::domain::{LayoutRoot, NodePath, RenderNode};
use crate::layout_engine::ports::LayoutEnginePort;
use crate::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::styling::adapters::lightningcss::LightningCssAdapter;
use crate::styling::domain::{ClassNameList, ComputedStyle, StyleSheetName};
use crate::styling::ports::CssParserPort;
use crate::vdom::domain::styling_bridge::StylePass;
use crate::vdom::domain::{
    AnchorSegment, ElementSelectors, Interactions, NodeKey, NodeRef, SurfaceSpace, TextContent,
    VNode,
};
use cranky_canvas::ports::canvas::{CanvasCall, RecordingCanvas};
use cranky_canvas::ports::text::{TextFont, TextMeasurer};
use cranky_primitives::geometry::{Position, Rect, Size};
use cranky_primitives::{BarName, ModuleKey, ModuleName, ModuleOptions, SizeConstraint};
use cranky_test_utils::capture_logs;

struct Measurer;

impl TextMeasurer for Measurer {
    fn measure(&mut self, _text: &str, _font: TextFont<'_>) -> Size {
        Size::new(20, 16)
    }
}

/// A 40 px high list with a 4 px padding, so its content box starts at 4 and is 32 px high.
const BOX_CSS: &str = ".list { display: flex; flex-direction: column; height: 40px; padding: 4px; \
                       overflow-y: scroll; } .row { margin-bottom: 2px; }";

fn selectors(class: &str) -> ElementSelectors {
    ElementSelectors::new(Some(ClassNameList::parse(class).unwrap()), None)
}

/// A list of `rows` texts named by their number, laid out under `css`.
fn list(css: &str, rows: usize) -> RenderNode {
    let sheet = LightningCssAdapter::new()
        .parse_stylesheet(StyleSheetName::new("test").unwrap(), css)
        .unwrap();
    let resolver = CompositeStyleResolver::new(vec![sheet]);
    let texts = (0..rows)
        .map(|row| {
            let content = TextContent::new(row.to_string());
            VNode::new_text(content, selectors("row"), Interactions::default())
        })
        .collect();
    let styled = VNode::new_flex(texts, selectors("list"), Interactions::default())
        .resolve_styles(&StylePass::for_main_bar(&resolver));
    let root = LayoutRoot::new(styled, Position::new(0, 0), SizeConstraint::none());
    TaffyLayoutAdapter::new()
        .calculate_layout(root, &mut Measurer)
        .unwrap()
}

/// The texts painting `node` draws, and whether the canvas was clipped around them.
fn painted(node: &RenderNode) -> (Vec<String>, Vec<&'static str>) {
    let mut canvas = RecordingCanvas::default();
    node.render_to_canvas(&mut canvas);
    let texts = canvas.calls().iter().filter_map(|call| match call {
        CanvasCall::Text { text, .. } => Some(text.clone()),
        _ => None,
    });
    (texts.collect(), canvas.kinds())
}

fn row_tops(node: &RenderNode) -> Vec<i32> {
    node.children().iter().map(|row| row.rect().y()).collect()
}

#[test]
fn the_box_keeps_its_size_and_its_rows_theirs() {
    let node = list(BOX_CSS, 5);

    assert_eq!(node.rect().height(), 40);
    assert_eq!(row_tops(&node), [4, 22, 40, 58, 76]);
    assert!(node.children().iter().all(|row| row.rect().height() == 16));
}

#[test]
fn the_content_box_is_the_box_without_its_padding() {
    let node = list(BOX_CSS, 1);

    let area = node.clip_box().unwrap();

    assert_eq!((area.y(), area.height()), (4, 32));
    assert_eq!(area.x(), 4);
    assert_eq!(area.width(), node.rect().width().saturating_sub(8));
}

#[test]
fn only_rows_that_reach_the_content_box_are_drawn_inside_the_clip() {
    let (texts, kinds) = painted(&list(BOX_CSS, 5));

    assert_eq!(texts, ["0", "1"]);
    assert_eq!(kinds, ["clip", "text", "text", "unclip"]);
}

#[test]
fn scrolled_content_moves_which_rows_are_drawn() {
    let mut node = list(BOX_CSS, 5);

    node.scroll_content(30);

    assert_eq!(row_tops(&node), [-26, -8, 10, 28, 46]);
    assert_eq!(painted(&node).0, ["1", "2", "3"]);
}

#[test]
fn a_box_that_hides_clips_and_does_not_scroll() {
    let css = BOX_CSS.replace("overflow-y: scroll", "overflow-y: hidden");
    let node = list(&css, 5);

    assert!(!node.is_scroll_box());
    assert_eq!(painted(&node).0, ["0", "1"]);
}

#[test]
fn a_box_without_overflow_draws_everything() {
    let node = list(&BOX_CSS.replace("overflow-y: scroll;", ""), 5);

    assert_eq!(node.clip_box(), None);
    assert_eq!(painted(&node).0.len(), 5);
}

#[test]
fn hidden_below_reaches_the_lowest_row_and_its_margin() {
    let mut node = list(BOX_CSS, 5);

    // The last row ends at 92, its margin at 94, the content box at 36.
    assert_eq!(node.hidden_below(), Some(58));
    node.scroll_content(58);
    assert_eq!(node.hidden_below(), Some(0));
    assert_eq!(list(BOX_CSS, 1).hidden_below(), Some(-14));
    assert_eq!(list(BOX_CSS, 0).hidden_below(), None);
}

#[test]
fn a_point_outside_the_content_box_hits_no_row() {
    let node = list(BOX_CSS, 5);
    let deepest = |y| node.hit_test(Position::new(10, y)).len();

    assert_eq!(deepest(10), 2, "inside a row");
    assert_eq!(deepest(38), 1, "the padding, over the third row");
    assert_eq!(
        deepest(45),
        0,
        "below the box, where the third row would be"
    );
}

#[test]
fn a_scrolled_row_is_hit_where_it_now_is() {
    let mut node = list(BOX_CSS, 5);

    node.scroll_content(36);

    let hit = node.hit_test(Position::new(10, 10));
    assert_eq!(hit.last().unwrap().path().as_slice(), [2]);
}

fn keyed_ref(key: &str) -> NodeRef {
    let segment = AnchorSegment::new(
        NodePath::new(SurfaceSpace::Bar, vec![]),
        NodeKey::new(key).unwrap(),
    );
    NodeRef::new(vec![segment], NodePath::root_in(SurfaceSpace::Bar))
}

fn keyed(mut node: RenderNode, key: &str) -> RenderNode {
    if let RenderNode::Flex { node_key, .. } = &mut node {
        *node_key = Some(NodeKey::new(key).unwrap());
    }
    node
}

#[test]
fn a_scrolling_box_is_found_by_its_place_and_by_its_key() {
    let place = NodeRef::default();
    let mut unkeyed = list(BOX_CSS, 2);
    assert!(unkeyed.scroll_box_mut(&place).is_some());

    let mut node = keyed(list(BOX_CSS, 2), "a");
    assert!(node.scroll_box_mut(&keyed_ref("a")).is_some());
    assert!(node.scroll_box_mut(&keyed_ref("b")).is_none());
    assert!(node.scroll_box_mut(&place).is_none());
}

#[test]
fn a_box_that_only_clips_is_not_one_to_scroll() {
    let mut node = list(&BOX_CSS.replace("scroll", "hidden"), 2);

    assert!(node.scroll_box_mut(&NodeRef::default()).is_none());
}

fn module(name: &str) -> RenderNode {
    RenderNode::Module {
        path: NodePath::new(SurfaceSpace::Bar, vec![0]),
        node_key: None,
        rect: Rect::new(Position::new(0, 0), Size::new(10, 10)),
        key: ModuleKey::from_name(BarName::main(), ModuleName::new(name)),
        options: ModuleOptions::default(),
        style: ComputedStyle::default(),
        on_click: None,
        on_hover: None,
        tooltip: None,
        popup: None,
        panel: None,
    }
}

#[test]
fn a_module_in_a_clipping_box_is_left_out_and_warned_about_once() {
    let mut node = list(BOX_CSS, 0);
    let RenderNode::Flex { children, .. } = &mut node else {
        panic!("a list is a flex");
    };
    children.push(module("clipped-clock"));

    let mut layouts = Vec::new();
    let first = capture_logs(|| layouts = node.collect_module_layouts());
    let second = capture_logs(|| layouts = node.collect_module_layouts());

    assert_eq!(layouts.len(), 0);
    assert!(first.contains("clipped-clock"), "{first}");
    assert!(!second.contains("clipped-clock"), "{second}");
    assert_eq!(module("clipped-clock").collect_module_layouts().len(), 1);
}
