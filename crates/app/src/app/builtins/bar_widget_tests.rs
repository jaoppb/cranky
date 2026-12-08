//! Tests of the built-in root module of a bar, each one run against both the Lua and the Rhai
//! script so the two stay mirrored: its slots come from the bar's options and stack as a column in
//! a bar on the left or the right edge.

use super::vertical_bar_helper_tests::{
    init_in_bar, lay_out_bar, render_in_bar, render_in_vertical_bar, vertical_bar,
};
use cranky_module_runtime::ports::BarView;
use cranky_primitives::{DynamicValue, Edge, ModuleOptions};
use cranky_render::layout_engine::domain::RenderNode;
use cranky_render::vdom::domain::{VNode, VNodeKind};
use std::collections::HashMap;

const ENGINES: [&str; 2] = ["lua", "rhai"];

/// The `left`, `center` and `right` slot lists the tests configure.
fn slot_options() -> ModuleOptions {
    let slot = |names: &[&str]| {
        DynamicValue::Array(
            names
                .iter()
                .map(|name| DynamicValue::String((*name).to_string()))
                .collect(),
        )
    };
    ModuleOptions::new(HashMap::from([
        ("left".to_string(), slot(&["workspace"])),
        ("center".to_string(), slot(&["clock", "calendar"])),
        ("right".to_string(), slot(&["metrics"])),
    ]))
}

/// The root of `engine` as a module of `bar`, configured with [`slot_options`].
fn root_in(engine: &str, bar: &BarView) -> VNode {
    let module = init_in_bar(("bar", engine), slot_options(), bar);
    render_in_bar(module.as_ref(), bar)
}

/// The names of the modules embedded in each of the three slots of `root`, in order.
fn slot_modules(root: &VNode) -> Vec<Vec<String>> {
    root.children()
        .iter()
        .map(|slot| {
            slot.children()
                .iter()
                .filter_map(|child| match child.kind() {
                    VNodeKind::Module { name, .. } => Some(name.as_str().to_string()),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

/// The tree of `node` without its random node ids: each node's tag, classes and embedded module,
/// then its children in brackets.
fn shape(node: &VNode) -> String {
    let module = match node.kind() {
        VNodeKind::Module { name, .. } => name.as_str().to_string(),
        _ => String::new(),
    };
    let children: Vec<_> = node.children().iter().map(shape).collect();
    format!(
        "{:?}.{:?}.{module}[{}]",
        node.tag(),
        node.class_names(),
        children.join(",")
    )
}

#[test]
fn test_the_root_places_the_slots_from_the_options_of_its_bar() {
    let bar = vertical_bar(Edge::Left);
    for engine in ENGINES {
        let root = root_in(engine, &bar);
        assert_eq!(
            slot_modules(&root),
            [
                vec!["workspace"],
                vec!["clock", "calendar"],
                vec!["metrics"]
            ],
            "{engine}"
        );
    }
}

#[test]
fn test_the_root_has_no_slot_content_without_options() {
    for engine in ENGINES {
        let root = render_in_vertical_bar(("bar", engine), Edge::Left);
        assert_eq!(slot_modules(&root), [[""; 0]; 3], "{engine}");
    }
}

#[test]
fn test_the_lua_and_the_rhai_root_render_the_same_tree_in_a_vertical_bar() {
    for edge in [Edge::Left, Edge::Right] {
        let bar = vertical_bar(edge);
        let [lua, rhai] = ENGINES.map(|engine| shape(&root_in(engine, &bar)));
        assert_eq!(lua, rhai, "{edge:?}");
    }
}

#[test]
fn test_a_right_bar_renders_the_tree_of_a_left_bar() {
    for engine in ENGINES {
        let left = shape(&root_in(engine, &vertical_bar(Edge::Left)));
        let right = shape(&root_in(engine, &vertical_bar(Edge::Right)));
        assert_eq!(left, right, "{engine}");
    }
}

/// The rects of the left, center and right slots of the laid-out root `tree`.
fn slot_rects(tree: &RenderNode) -> Vec<(i32, i32)> {
    let RenderNode::Flex { children, .. } = tree else {
        panic!("a flex root");
    };
    assert_eq!(children.len(), 3, "three slots");
    children
        .iter()
        .map(|slot| (slot.rect().x(), slot.rect().y()))
        .collect()
}

#[test]
fn test_the_slots_stack_top_to_bottom_in_a_vertical_bar() {
    for edge in [Edge::Left, Edge::Right] {
        for engine in ENGINES {
            let root = root_in(engine, &vertical_bar(edge));
            let rects = slot_rects(&lay_out_bar(&root, edge, (40, 300)));
            let [left, center, right] = [rects[0], rects[1], rects[2]];
            assert_eq!(left.0, center.0, "{engine} {edge:?}: one column");
            assert_eq!(left.0, right.0, "{engine} {edge:?}: one column");
            assert!(left.1 < center.1, "{engine} {edge:?}: {rects:?}");
            assert!(center.1 <= right.1, "{engine} {edge:?}: {rects:?}");
        }
    }
}

#[test]
fn test_the_slots_stay_side_by_side_in_a_horizontal_bar() {
    for edge in [Edge::Top, Edge::Bottom] {
        for engine in ENGINES {
            let bar = BarView::new(cranky_primitives::BarName::new("top").unwrap(), edge, 40);
            let root = root_in(engine, &bar);
            let rects = slot_rects(&lay_out_bar(&root, edge, (300, 40)));
            let [left, center, right] = [rects[0], rects[1], rects[2]];
            assert_eq!(left.1, center.1, "{engine} {edge:?}: one row");
            assert_eq!(left.1, right.1, "{engine} {edge:?}: one row");
            assert!(left.0 < center.0, "{engine} {edge:?}: {rects:?}");
            assert!(center.0 <= right.0, "{engine} {edge:?}: {rects:?}");
        }
    }
}
