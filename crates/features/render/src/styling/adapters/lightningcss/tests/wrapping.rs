//! `white-space` and `line-clamp` through the cascade.
use crate::layout_engine::domain::StyledNode;
use crate::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::styling::adapters::lightningcss::LightningCssAdapter;
use crate::styling::domain::{ClassNameList, StyleSheetName};
use crate::styling::ports::CssParserPort;
use crate::vdom::domain::styling_bridge::StylePass;
use crate::vdom::domain::{ElementSelectors, Interactions, TextContent, VNode};
use cranky_canvas::ports::text::LineLimit;
use cranky_test_utils::capture_logs;
use std::num::NonZeroUsize;

/// The wrapping of a text of class `body` inside a flex container of class `card`, under `css`.
fn wrapping(css: &str) -> Option<LineLimit> {
    let sheet = LightningCssAdapter::new()
        .parse_stylesheet(StyleSheetName::new("test").unwrap(), css)
        .unwrap();
    let resolver = CompositeStyleResolver::new(vec![sheet]);
    let classed = |name| ElementSelectors::new(Some(ClassNameList::parse(name).unwrap()), None);
    let text = VNode::new_text(
        TextContent::new("hi".to_string()),
        classed("body"),
        Interactions::default(),
    );
    let root = VNode::new_flex(vec![text], classed("card"), Interactions::default());
    let StyledNode::Flex { children, .. } =
        root.resolve_styles(&StylePass::for_main_bar(&resolver))
    else {
        panic!("expected a Flex root");
    };
    children.first().and_then(|child| child.style().wrapping())
}

fn lines(most: usize) -> Option<LineLimit> {
    NonZeroUsize::new(most).map(LineLimit::Lines)
}

#[test]
fn only_pre_wrap_wraps() {
    assert_eq!(wrapping(""), None);
    assert_eq!(
        wrapping(".body { white-space: pre-wrap; }"),
        Some(LineLimit::Unlimited)
    );
    assert_eq!(wrapping(".body { line-clamp: 2; }"), None);
}

#[test]
fn white_space_is_inherited_and_can_be_taken_back() {
    let card = ".card { white-space: pre-wrap; }";

    assert_eq!(wrapping(card), Some(LineLimit::Unlimited));
    for own in ["pre", "initial"] {
        let css = format!("{card} .body {{ white-space: {own}; }}");
        assert_eq!(wrapping(&css), None, "{own}");
    }
    for own in ["inherit", "unset", "var(--missing)"] {
        let css = format!("{card} .body {{ white-space: {own}; }}");
        assert_eq!(wrapping(&css), Some(LineLimit::Unlimited), "{own}");
    }
}

#[test]
fn line_clamp_is_not_inherited() {
    let css = ".card { white-space: pre-wrap; line-clamp: 2; }";

    assert_eq!(wrapping(css), Some(LineLimit::Unlimited));
    assert_eq!(
        wrapping(&format!("{css} .body {{ line-clamp: 3; }}")),
        lines(3)
    );
}

#[test]
fn line_clamp_takes_none_and_var() {
    let base = ".body { white-space: pre-wrap; line-clamp: 2; }";

    for lifted in ["none", "initial", "unset"] {
        let css = format!("{base} .card .body {{ line-clamp: {lifted}; }}");
        assert_eq!(wrapping(&css), Some(LineLimit::Unlimited), "{lifted}");
    }
    let through_var = ".body { --most: 4; white-space: pre-wrap; line-clamp: var(--most); }";
    assert_eq!(wrapping(through_var), lines(4));
}

#[test]
fn unknown_values_are_ignored_with_a_warning() {
    for declaration in [
        "white-space: normal",
        "white-space: nowrap",
        "white-space: banana",
        "line-clamp: 0",
        "line-clamp: two",
    ] {
        let css = format!(".body {{ white-space: pre-wrap; line-clamp: 2; {declaration}; }}");
        let mut found = None;
        let logs = capture_logs(|| found = wrapping(&css));

        assert_eq!(found, lines(2), "{declaration}");
        assert!(logs.contains("unknown value"), "{declaration}: {logs}");
    }
}
