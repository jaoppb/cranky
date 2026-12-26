//! `font-weight` through the cascade: inheritance, `bolder` and `lighter`, the CSS-wide
//! keywords and `var()`.
use super::support::parse;
use crate::layout_engine::domain::StyledNode;
use crate::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::styling::domain::{ClassNameList, ElementId};
use crate::vdom::domain::styling_bridge::StylePass;
use crate::vdom::domain::{ElementSelectors, Interactions, TextContent, VNode};
use cranky_config::domain::FontWeight;

fn selectors(class: &str) -> ElementSelectors {
    ElementSelectors::new(
        Some(ClassNameList::parse(class).unwrap()),
        Some(ElementId::new(class).unwrap()),
    )
}

/// The weight of the text of a `.root` over a `.container` over a `.label`, under `sheet`.
fn label_weight(sheet: &str) -> Option<u16> {
    let label = VNode::new_text(
        TextContent::new("x".to_string()),
        selectors("label"),
        Interactions::default(),
    );
    let container = VNode::new_flex(vec![label], selectors("container"), Interactions::default());
    let root = VNode::new_flex(vec![container], selectors("root"), Interactions::default());
    let resolver = CompositeStyleResolver::new(vec![parse("module", sheet)]);
    let mut node = &root.resolve_styles(&StylePass::for_main_bar(&resolver));
    while let StyledNode::Flex { children, .. } = node {
        node = &children[0];
    }
    node.style().font_weight().map(FontWeight::value)
}

fn assert_weights(cases: &[(&str, Option<u16>)]) {
    for (sheet, expected) in cases {
        assert_eq!(label_weight(sheet), *expected, "{sheet}");
    }
}

#[test]
fn test_the_weight_is_inherited_and_overridden_below() {
    assert_weights(&[
        ("", None),
        (".root { font-weight: bold; }", Some(700)),
        (
            ".root { font-weight: bold; } .label { font-weight: 300; }",
            Some(300),
        ),
    ]);
}

#[test]
fn test_bolder_and_lighter_step_from_the_parents_weight() {
    for (parent, bolder, lighter) in [
        (1, 400, 1),
        (100, 400, 100),
        (349, 400, 100),
        (350, 700, 100),
        (549, 700, 100),
        (550, 900, 400),
        (749, 900, 400),
        (750, 900, 700),
        (900, 900, 700),
        (950, 950, 700),
    ] {
        for (keyword, expected) in [("bolder", bolder), ("lighter", lighter)] {
            let sheet = format!(
                ".container {{ font-weight: {parent}; }} .label {{ font-weight: {keyword}; }}"
            );
            assert_eq!(
                label_weight(&sheet),
                Some(expected),
                "{keyword} than {parent}"
            );
        }
    }
}

#[test]
fn test_bolder_is_relative_to_the_parent_not_to_an_earlier_rule() {
    assert_weights(&[
        (".label { font-weight: bolder; }", Some(700)),
        (
            ".label { font-weight: 900; font-weight: bolder; }",
            Some(700),
        ),
        (
            ".label { font-weight: bolder; font-weight: 500; }",
            Some(500),
        ),
        (".root { font-weight: bolder; }", Some(700)),
    ]);
}

#[test]
fn test_the_css_wide_keywords() {
    let under_bold = |value: &str| {
        format!(
            ".root {{ font-weight: bold; }} .label {{ font-weight: 100; }} \
             .label {{ font-weight: {value}; }}"
        )
    };
    assert_eq!(label_weight(&under_bold("inherit")), Some(700));
    assert_eq!(label_weight(&under_bold("unset")), Some(700));
    assert_eq!(label_weight(&under_bold("initial")), None);
}

#[test]
fn test_the_weight_through_var() {
    assert_weights(&[
        (
            ".root { --w: bold; } .label { font-weight: var(--w); }",
            Some(700),
        ),
        (
            ".root { --w: 600; } .label { font-weight: var(--w); }",
            Some(600),
        ),
        (
            ".root { --w: bolder; font-weight: 600; } .label { font-weight: var(--w); }",
            Some(900),
        ),
        (
            ".root { font-weight: 600; } .label { font-weight: var(--none); }",
            Some(600),
        ),
        (".label { font-weight: var(--none, 200); }", Some(200)),
        (
            ".root { --w: heavy; font-weight: 600; } .label { font-weight: var(--w); }",
            Some(600),
        ),
    ]);
}
