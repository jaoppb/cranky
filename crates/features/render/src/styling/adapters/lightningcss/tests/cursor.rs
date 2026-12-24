//! `cursor`: the keywords, what is dropped with a warning, and inheritance.
use super::declared;
use super::support::{class_style, parse, resolve};
use crate::styling::domain::{ElementIdentity, ElementQuery, InheritedStyle};
use cranky_primitives::cursor::CursorShape;
use cranky_test_utils::capture_logs;

fn cursor(declarations: &str) -> Option<CursorShape> {
    declared(declarations).cursor()
}

/// The cursor a `text` child gets from the `css` that also styles its `flex` parent.
fn inherited_cursor(css: &str) -> Option<CursorShape> {
    let sheet = parse("test", css);
    let parent = ElementQuery::new(ElementIdentity::new("flex", None, &[]), &[], None);
    let child = ElementQuery::new(ElementIdentity::new("text", None, &[]), &[], None);
    let (_, inherited) = sheet.resolve_style(&parent, &InheritedStyle::default());
    sheet.resolve_style(&child, &inherited).0.cursor()
}

#[test]
fn a_keyword_declares_its_shape() {
    assert_eq!(cursor("cursor: pointer"), Some(CursorShape::Pointer));
    assert_eq!(cursor("cursor: NS-RESIZE"), Some(CursorShape::NsResize));
    assert_eq!(cursor("cursor: none"), Some(CursorShape::Hidden));
    assert_eq!(cursor("color: red"), None);
}

#[test]
fn auto_declares_no_shape() {
    assert_eq!(cursor("cursor: pointer; cursor: auto"), None);
}

#[test]
fn an_unsupported_value_keeps_the_earlier_one_and_warns_once() {
    let mut shapes = Vec::new();
    let logs = capture_logs(|| {
        for _ in 0..2 {
            shapes.push(cursor("cursor: grab; cursor: url(hand.png), pointer"));
            shapes.push(cursor("cursor: wiggle"));
        }
    });
    assert_eq!(shapes, [Some(CursorShape::Grab), None].repeat(2));
    assert_eq!(
        logs.matches("unsupported cursor value").count(),
        2,
        "{logs}"
    );
}

#[test]
fn a_child_inherits_the_cursor_unless_it_declares_one_or_auto() {
    let from_parent = "flex { cursor: help; }";
    assert_eq!(inherited_cursor(from_parent), Some(CursorShape::Help));
    let own = "flex { cursor: help; } text { cursor: text; }";
    assert_eq!(inherited_cursor(own), Some(CursorShape::Text));
    for keyword in ["auto", "initial"] {
        let reset = format!("flex {{ cursor: help; }} text {{ cursor: {keyword}; }}");
        assert_eq!(inherited_cursor(&reset), None, "{keyword}");
    }
    for keyword in ["inherit", "unset"] {
        let kept = format!("flex {{ cursor: help; }} text {{ cursor: move; cursor: {keyword}; }}");
        assert_eq!(
            inherited_cursor(&kept),
            Some(CursorShape::Help),
            "{keyword}"
        );
    }
}

#[test]
fn a_var_names_the_shape_and_an_unresolved_one_inherits() {
    let through_var = "flex { --hand: pointer; } text { cursor: var(--hand); }";
    assert_eq!(inherited_cursor(through_var), Some(CursorShape::Pointer));
    let missing = "flex { cursor: help; } text { cursor: move; cursor: var(--none); }";
    assert_eq!(inherited_cursor(missing), Some(CursorShape::Help));
    let not_a_cursor = "flex { cursor: help; --hand: 4px; } text { cursor: var(--hand); }";
    assert_eq!(inherited_cursor(not_a_cursor), Some(CursorShape::Help));
}

#[test]
fn a_class_rule_overrides_an_element_rule() {
    let sheet = parse(
        "test",
        "flex { cursor: help; } .wide { cursor: col-resize; }",
    );
    let class = class_style(&*sheet, "flex", "wide");
    assert_eq!(class.cursor(), Some(CursorShape::ColResize));
    let plain = ElementQuery::new(ElementIdentity::new("flex", None, &[]), &[], None);
    assert_eq!(resolve(&*sheet, &plain).cursor(), Some(CursorShape::Help));
}
