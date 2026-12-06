use crate::features::render::layout_engine::domain::LayoutRoot;
use crate::features::render::layout_engine::ports::LayoutEnginePort;
use crate::features::render::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::features::render::styling::adapters::lightningcss::LightningCssAdapter;
use crate::features::render::styling::domain::{ClassNameList, CssLength, StyleSheetName};
use crate::features::render::styling::ports::CssParserPort;
use crate::features::render::vdom::domain::{ElementSelectors, Interactions, VNode};
use crate::shared::canvas::ports::text::TextFont;
use crate::shared::canvas::ports::text::TextMeasurer;
use cranky_primitives::SizeConstraint;
use cranky_primitives::geometry::{Position, Size};

/// A measurer whose embedded child reports the calendar's own 240x190 default and whose text
/// takes no room.
struct CalendarMeasurer;
impl TextMeasurer for CalendarMeasurer {
    fn measure(&mut self, _t: &str, _font: TextFont<'_>) -> Size {
        Size::new(0, 0)
    }
    fn measure_module(&self, _key: &cranky_primitives::ModuleKey) -> Option<Size> {
        Some(Size::new(240, 190))
    }
}

/// A resolver over the shipped `base.css` and `clock.css`, in that order.
fn shipped_clock_resolver() -> CompositeStyleResolver {
    let parser = LightningCssAdapter::new();
    let sheets = [
        (
            "base",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/styles/base.css"
            )),
        ),
        (
            "clock",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/styles/clock.css"
            )),
        ),
    ]
    .into_iter()
    .map(|(name, css)| {
        parser
            .parse_stylesheet(StyleSheetName::new(name).unwrap(), css)
            .unwrap()
    })
    .collect();
    CompositeStyleResolver::new(sheets)
}

/// The module node the clock popup embeds the calendar through, with the `calendar` class.
fn calendar_embed() -> VNode {
    VNode::new_module(
        crate::features::render::vdom::domain::ModuleParams::new(
            cranky_primitives::ModuleName::new("calendar".to_string()),
            None,
            cranky_primitives::ModuleOptions::default(),
        ),
        ElementSelectors::new(Some(ClassNameList::parse("calendar").unwrap()), None),
        Interactions::default(),
    )
}

#[test]
fn test_shipped_clock_css_gives_the_calendar_embed_a_280_wide_host() {
    // Issue #9: the popup measured ~240 wide even though `clock.css` sets
    // `.calendar { min-width: 280px }` on the embed node. Resolve the real
    // shipped sheets against a real Module node and lay it out with the
    // child reporting its own 240 default.
    let resolver = shipped_clock_resolver();
    let styled = calendar_embed().resolve_styles(&resolver, None);
    assert_eq!(styled.style().min_width(), Some(CssLength::Pixels(280.0)));

    let mut engine =
        crate::features::render::layout_engine::adapters::taffy::TaffyLayoutAdapter::new();
    let node = engine
        .calculate_layout(
            LayoutRoot::new(styled, Position::new(0, 0), SizeConstraint::none()),
            &mut CalendarMeasurer,
        )
        .unwrap();
    assert_eq!(node.rect().width(), 280);
}
