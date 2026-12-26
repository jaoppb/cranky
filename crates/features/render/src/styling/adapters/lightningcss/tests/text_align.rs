use super::support::painted_texts;
use crate::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use crate::layout_engine::domain::LayoutRoot;
use crate::layout_engine::domain::StyledNode;
use crate::layout_engine::ports::LayoutEnginePort;
use crate::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::styling::adapters::lightningcss::LightningCssAdapter;
use crate::styling::domain::{ClassNameList, StyleSheetName};
use crate::styling::ports::CssParserPort;
use crate::vdom::domain::{ElementSelectors, Interactions, TextContent, VNode};
use cranky_canvas::ports::text::TextFont;
use cranky_canvas::ports::text::TextMeasurer;
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::{TextAlign, TextAlignment};

fn resolver(css: &str) -> CompositeStyleResolver {
    let sheet = LightningCssAdapter::new()
        .parse_stylesheet(StyleSheetName::new("test").unwrap(), css)
        .unwrap();
    CompositeStyleResolver::new(vec![sheet])
}

fn text(content: &str, class: Option<&str>) -> VNode {
    VNode::new_text(
        TextContent::new(content.to_string()),
        ElementSelectors::new(
            class.map(|names| ClassNameList::parse(names).unwrap()),
            None,
        ),
        Interactions::default(),
    )
}

/// Resolves `css` against a flex parent (optionally classed) holding one
/// text child, returning the child's `text-align`.
fn child_align(
    css: &str,
    parent_class: Option<&str>,
    child_class: Option<&str>,
) -> Option<TextAlign> {
    let root = VNode::new_flex(
        vec![text("hi", child_class)],
        ElementSelectors::new(
            parent_class.map(|names| ClassNameList::parse(names).unwrap()),
            None,
        ),
        Interactions::default(),
    );
    let StyledNode::Flex { children, .. } = root.resolve_styles(
        &crate::vdom::domain::styling_bridge::StylePass::for_main_bar(&resolver(css)),
    ) else {
        panic!("expected a Flex root");
    };
    children
        .first()
        .and_then(|child| child.style().text_align())
}

#[test]
fn test_text_align_keywords_parse() {
    for (keyword, expected) in [
        ("left", TextAlign::Left),
        ("center", TextAlign::Center),
        ("right", TextAlign::Right),
    ] {
        let css = format!("text {{ text-align: {keyword}; }}");
        assert_eq!(child_align(&css, None, None), Some(expected), "{keyword}");
    }
}

#[test]
fn test_unsupported_text_align_keywords_stay_undeclared() {
    for keyword in ["justify", "start", "end"] {
        let css = format!("text {{ text-align: {keyword}; }}");
        assert_eq!(child_align(&css, None, None), None, "{keyword}");
    }
}

#[test]
fn test_text_align_inherits_from_parent() {
    let css = "flex { text-align: center; }";
    assert_eq!(child_align(css, None, None), Some(TextAlign::Center));
}

#[test]
fn test_own_text_align_wins_over_inherited() {
    let css = "flex { text-align: center; } text { text-align: right; }";
    assert_eq!(child_align(css, None, None), Some(TextAlign::Right));
}

#[test]
fn test_text_align_initial_resets_inheritance() {
    let css = "flex { text-align: center; } text { text-align: initial; }";
    assert_eq!(child_align(css, None, None), None);
}

#[test]
fn test_text_align_inherit_keyword_pulls_parent_value() {
    let css = "flex { text-align: right; } text { text-align: inherit; }";
    assert_eq!(child_align(css, None, None), Some(TextAlign::Right));
}

struct EightPerChar;
impl TextMeasurer for EightPerChar {
    fn measure(&mut self, text: &str, _font: TextFont<'_>) -> Size {
        Size::new(u32::try_from(text.len()).unwrap_or(0).saturating_mul(8), 16)
    }
}

/// The selectors of a calendar container carrying the classes `names`.
fn classed(names: &str) -> ElementSelectors {
    ElementSelectors::new(Some(ClassNameList::parse(names).unwrap()), None)
}

/// The calendar header: the title between its previous and next nav buttons.
fn calendar_header() -> VNode {
    VNode::new_flex(
        vec![
            text("<", Some("chip nav")),
            text("May 2026", Some("title")),
            text(">", Some("chip nav")),
        ],
        classed("header"),
        Interactions::default(),
    )
}

/// A calendar-shaped tree: the header, the weekday row and a week of day cells.
fn calendar_tree() -> VNode {
    let days = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
        .iter()
        .map(|day| text(day, Some("weekday")))
        .collect();
    let weekdays = VNode::new_grid(days, classed("weekdays"), Interactions::default());
    let cells = (1..=7)
        .map(|day| text(&day.to_string(), Some("day")))
        .collect();
    let grid = VNode::new_grid(cells, classed("grid"), Interactions::default());
    VNode::new_flex(
        vec![calendar_header(), weekdays, grid],
        classed("root"),
        Interactions::default(),
    )
}

/// Lays out a calendar-shaped tree under the shipped `calendar.css` and
/// returns every `draw_text` call as `(text, alignment)` in paint order.
fn paint_calendar() -> Vec<(String, TextAlignment)> {
    // With `base.css`, whose tokens size the calendar.
    let resolver = resolver(concat!(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/base.css"
        )),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/calendar.css"
        ))
    ));
    let styled = calendar_tree()
        .resolve_styles(&crate::vdom::domain::styling_bridge::StylePass::for_main_bar(&resolver));
    let laid_out = TaffyLayoutAdapter::new()
        .calculate_layout(
            LayoutRoot::new(
                styled,
                Position::new(0, 0),
                SizeConstraint::new(Some(280), None),
            ),
            &mut EightPerChar,
        )
        .unwrap();
    painted_texts(&laid_out)
}

#[test]
fn test_calendar_title_is_centered_across_the_space_between_nav_buttons() {
    let calls = paint_calendar();
    let (_, title) = calls
        .iter()
        .find(|(painted, _)| painted == "May 2026")
        .unwrap();
    // 280 host - 2*12 padding - 2*1 border = 254 header; each nav button is
    // 8 (glyph) + 2*8 padding = 24 wide, so `flex-grow: 1` must hand the
    // title the remaining 206, not just its own 64-wide glyph run.
    assert_eq!(*title, TextAlignment::new(TextAlign::Center, 206));
}

#[test]
fn test_calendar_day_and_weekday_cells_are_centered_in_their_column() {
    let calls = paint_calendar();
    for label in ["Su", "Sa", "1", "7"] {
        let (_, alignment) = calls.iter().find(|(painted, _)| painted == label).unwrap();
        assert_eq!(alignment.align(), TextAlign::Center, "{label}");
        // 7 columns and 6 gaps of 4px across 254: ~32px wide (days lose 2*4px of padding),
        // far more than the 16px glyph run a content-sized box would give.
        assert!(alignment.available_width() >= 24, "{label}: {alignment:?}");
    }
}
