//! `width: auto` and `height: auto` on a leaf or an embedded module mean what declaring nothing
//! means: the content's size, or the size the module reports.

use super::support::parse;
use crate::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use crate::layout_engine::domain::{LayoutRoot, RenderNode};
use crate::layout_engine::ports::LayoutEnginePort;
use crate::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::styling::domain::{ClassNameList, Orientation, ProgressValue};
use crate::vdom::domain::styling_bridge::StylePass;
use crate::vdom::domain::{
    ElementSelectors, ImageContent, Interactions, ModuleParams, ProgressBar, TextContent, VNode,
};
use cranky_canvas::ports::text::TextFont;
use cranky_canvas::ports::text::TextMeasurer;
use cranky_primitives::geometry::{Position, Size};
use cranky_primitives::{ModuleKey, ModuleName, ModuleOptions, SizeConstraint};

/// Measures every text at 50x20 and every module at 150x28.
struct ContentMeasurer;

impl TextMeasurer for ContentMeasurer {
    fn measure(&mut self, _text: &str, _font: TextFont<'_>) -> Size {
        Size::new(50, 20)
    }

    fn measure_module(&self, _key: &ModuleKey) -> Option<Size> {
        Some(Size::new(150, 28))
    }
}

type Leaf = fn(ElementSelectors) -> VNode;

fn text(selectors: ElementSelectors) -> VNode {
    let content = TextContent::new("value".to_string());
    VNode::new_text(content, selectors, Interactions::default())
}

fn progress(selectors: ElementSelectors) -> VNode {
    let bar = ProgressBar::new(ProgressValue::new(0.5).unwrap(), Orientation::Horizontal);
    VNode::new_progress(bar, selectors, Interactions::default())
}

fn rect(selectors: ElementSelectors) -> VNode {
    VNode::new_rect(selectors, Interactions::default())
}

fn image(selectors: ElementSelectors) -> VNode {
    let content = ImageContent::new(vec![0; 4], Size::new(1, 1));
    VNode::new_image(content, selectors, None)
}

fn module(selectors: ElementSelectors) -> VNode {
    let name = ModuleName::new("clock".to_string());
    let params = ModuleParams::new(name, None, ModuleOptions::default());
    VNode::new_module(params, selectors, Interactions::default())
}

/// Every kind of node that is sized from its content, with that size.
const LEAVES: [(&str, Leaf, Size); 5] = [
    ("text", text, Size::new(50, 20)),
    ("progress", progress, Size::new(40, 8)),
    ("rect", rect, Size::new(10, 10)),
    ("image", image, Size::new(24, 24)),
    ("module", module, Size::new(150, 28)),
];

const LENGTHS: &str = ".item { width: 90px; height: 70px; }";

/// `leaf` carrying the class `item`, styled by `css` and laid out at the origin.
fn lay_out(leaf: Leaf, css: &str) -> RenderNode {
    let resolver = CompositeStyleResolver::new(vec![parse("test", css)]);
    let selectors = ElementSelectors::new(Some(ClassNameList::parse("item").unwrap()), None);
    let styled = leaf(selectors).resolve_styles(&StylePass::for_main_bar(&resolver));
    let root = LayoutRoot::new(styled, Position::new(0, 0), SizeConstraint::none());
    TaffyLayoutAdapter::new()
        .calculate_layout(root, &mut ContentMeasurer)
        .unwrap()
}

fn size_of(leaf: Leaf, css: &str) -> Size {
    *lay_out(leaf, css).rect().size()
}

#[test]
fn auto_sizes_a_leaf_as_no_declaration_does() {
    let sheets = [
        ".item { width: auto; height: auto; }".to_string(),
        "* { --size: auto; } .item { width: var(--size); height: var(--size); }".to_string(),
        format!("{LENGTHS} .item {{ width: auto; height: auto; }}"),
        format!(
            "* {{ --size: auto; }} {LENGTHS} .item {{ width: var(--size); height: var(--size); }}"
        ),
    ];
    for (kind, leaf, content) in LEAVES {
        assert_eq!(size_of(leaf, ""), content, "{kind} with no declaration");
        for css in &sheets {
            assert_eq!(size_of(leaf, css), content, "{kind} under {css}");
        }
    }
}

#[test]
fn auto_on_one_axis_leaves_the_other_declared() {
    let narrow = format!("{LENGTHS} .item {{ width: auto; }}");
    let short = format!("{LENGTHS} .item {{ height: auto; }}");
    for (kind, leaf, content) in LEAVES {
        let width_auto = Size::new(content.width(), 70);
        assert_eq!(size_of(leaf, &narrow), width_auto, "{kind}");
        let height_auto = Size::new(90, content.height());
        assert_eq!(size_of(leaf, &short), height_auto, "{kind}");
    }
}

/// A declared height pins the embedded child to it; `auto` declares none, so the child keeps
/// following its content.
#[test]
fn an_embedded_module_with_auto_height_is_not_pinned() {
    let constraint = |css: &str| {
        lay_out(module, css).collect_module_layouts()[0]
            .bounds()
            .constraint()
    };
    let undeclared = constraint("");
    assert_eq!(undeclared.height(), None);
    assert_eq!(constraint(".item { height: auto; }"), undeclared);
    assert_eq!(
        constraint("* { --size: auto; } .item { height: var(--size); }"),
        undeclared
    );
}
