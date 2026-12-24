//! The `bar` selector: the top element a bar's root module draws on the bar, and nothing else.
use super::support::parse;
use crate::layout_engine::domain::StyledNode;
use crate::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::styling::domain::ClassNameList;
use crate::vdom::domain::styling_bridge::{StylePass, TreeRole};
use crate::vdom::domain::{ElementSelectors, Interactions, PopupSpec, VNode};
use cranky_config::domain::BorderRadius;
use cranky_primitives::{BarName, BarVariant};

fn flex(class: &str, children: Vec<VNode>) -> VNode {
    let selectors = ElementSelectors::new(Some(ClassNameList::parse(class).unwrap()), None);
    VNode::new_flex(children, selectors, Interactions::default())
}

/// The radius `css` gives the root, its child and its popup's content in a tree of `role`.
fn radii(css: &str, role: TreeRole) -> [Option<f32>; 3] {
    let tree = flex("root", vec![flex("child", vec![])])
        .with_popup(PopupSpec::new(Box::new(flex("popup", vec![]))));
    let resolver = CompositeStyleResolver::new(vec![parse("bar", css)]);
    let bar = BarVariant::of_bar(BarName::main());
    let styled = tree.resolve_styles(&StylePass::new(&resolver, &bar).with_tree_role(role));
    let StyledNode::Flex {
        style,
        children,
        popup,
        ..
    } = &styled
    else {
        panic!("expected a Flex root");
    };
    let radius = |node: &StyledNode| {
        let StyledNode::Flex { style, .. } = node else {
            panic!("expected a Flex");
        };
        style.border_radius().map(BorderRadius::value)
    };
    [
        style.border_radius().map(BorderRadius::value),
        radius(&children[0]),
        radius(popup.as_ref().unwrap().content()),
    ]
}

#[test]
fn bar_matches_only_the_top_element_of_a_bar_root_on_the_bar() {
    let css = "bar { border-radius: 5px; }";
    assert_eq!(radii(css, TreeRole::BarRoot), [Some(5.0), None, None]);
}

#[test]
fn bar_matches_nothing_in_a_placed_module() {
    let css = "bar { border-radius: 5px; }";
    assert_eq!(radii(css, TreeRole::Placed), [None, None, None]);
}

#[test]
fn a_class_rule_wins_over_bar() {
    let css = ".root { border-radius: 2px; } bar { border-radius: 5px; }";
    assert_eq!(radii(css, TreeRole::BarRoot)[0], Some(2.0));
}
