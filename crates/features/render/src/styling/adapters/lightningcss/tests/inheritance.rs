use crate::layout_engine::domain::StyledNode;
use crate::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::styling::adapters::lightningcss::LightningCssAdapter;
use crate::styling::domain::{ComputedStyle, CssLength, StyleSheetName};
use crate::styling::ports::CssParserPort;
use crate::vdom::domain::{ElementSelectors, Interactions, TextContent, VNode};
use cranky_config::domain::FontSize;
use cranky_primitives::color::DrawingColor;

/// The style the sheet `css` gives the text child of a `flex` root, both without selectors,
/// so the child sees whatever the root passes on.
fn text_child_style(css: &str) -> ComputedStyle {
    let sheet = LightningCssAdapter::new()
        .parse_stylesheet(StyleSheetName::new("test").unwrap(), css)
        .unwrap();
    let resolver = CompositeStyleResolver::new(vec![sheet]);

    let child = VNode::new_text(
        TextContent::new("hi".to_string()),
        ElementSelectors::default(),
        Interactions::default(),
    );
    let root = VNode::new_flex(
        vec![child],
        ElementSelectors::default(),
        Interactions::default(),
    );

    let styled = root
        .resolve_styles(&crate::vdom::domain::styling_bridge::StylePass::for_main_bar(&resolver));
    let StyledNode::Flex { children, .. } = &styled else {
        panic!("expected a Flex root");
    };
    let StyledNode::Text { style, .. } = &children[0] else {
        panic!("expected a Text child");
    };
    style.clone()
}

#[test]
fn test_color_inherits_through_vdom_tree() {
    // The bug this stage fixes: `bar { color: ... }` in base.css never used
    // to reach a child text node, because resolution had no notion of
    // inheritance at all. Here `flex` stands in for the root (VNode's tag is
    // fixed per node kind, not customizable to "bar" in a unit test).
    let style = text_child_style("flex { color: #7aa2f7; }");
    assert_eq!(
        style.color(),
        Some(&DrawingColor::parse("#7aa2f7").unwrap())
    );
}

#[test]
fn test_own_declared_color_wins_over_inherited() {
    let style = text_child_style("flex { color: #7aa2f7; } text { color: #ffffff; }");
    assert_eq!(
        style.color(),
        Some(&DrawingColor::parse("#ffffff").unwrap())
    );
}

#[test]
fn test_em_resolves_through_vdom_tree_not_hardcoded_16px() {
    // flex's own font-size is 20px; text's em is relative to its *parent*
    // (flex's 20px), giving text a resolved font-size of 30px. text's own
    // width is then relative to *its own* resolved font-size (30px), not
    // flex's — 2em -> 60px, not the old hardcoded-16 guess of 32px.
    let style =
        text_child_style("flex { font-size: 20px; } text { font-size: 1.5em; width: 2em; }");
    assert_eq!(style.font_size().map(FontSize::value), Some(30.0));
    assert_eq!(style.width(), Some(CssLength::Pixels(60.0)));
}

#[test]
fn test_custom_property_inherits_and_var_resolves_through_vdom_tree() {
    // --bg is declared on the root only; the child never redeclares it, so
    // this proves inheritance (not just substitution) actually works
    // end-to-end, not merely within one element's own declarations.
    let style = text_child_style("flex { --bg: #7aa2f7; } text { background-color: var(--bg); }");
    assert_eq!(
        style.background(),
        Some(&DrawingColor::parse("#7aa2f7").unwrap())
    );
}

#[test]
fn test_object_fit_is_not_inherited() {
    let style = text_child_style("flex { object-fit: cover; }");
    assert_eq!(style.object_fit(), None);
}
