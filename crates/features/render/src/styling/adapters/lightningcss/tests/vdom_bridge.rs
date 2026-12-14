//! The vdom styling bridge read through the real lightningcss resolver: what it tells the
//! cascade about a node's place among its siblings.
use super::support::parse;
use crate::layout_engine::domain::{StyledNode, StyledSlider};
use crate::styling::adapters::fs_loader::CompositeStyleResolver;
use crate::styling::domain::{
    ClassNameList, ComputedStyle, CssLength, Opacity, Orientation, ProgressValue,
};
use crate::vdom::domain::styling_bridge::StylePass;
use crate::vdom::domain::{
    ElementSelectors, InteractedNodes, InteractionContext, Interactions, NodePath, NodeRef,
    ProgressBar, SliderSpec, SurfaceSpace, VNode,
};
use cranky_primitives::MonitorFocus;

/// One opacity per sibling position: first, second and last.
const SIBLING_CSS: &str = ".x:first-child { opacity: 0.1; }
             .x:nth-child(2) { opacity: 0.5; }
             .x:last-child { opacity: 0.9; }";

/// The vdom bridge tells the cascade where each child sits among its siblings:
/// `:first-child`, `:nth-child(2)` and `:last-child` style the first, second
/// and third of three children.
#[test]
fn test_structural_pseudo_classes_follow_the_vnode_sibling_position() {
    let resolver = CompositeStyleResolver::new(vec![parse("test", SIBLING_CSS)]);
    let child = || {
        VNode::new_flex(
            Vec::new(),
            ElementSelectors::new(Some(ClassNameList::parse("x").unwrap()), None),
            Interactions::default(),
        )
    };
    let parent = VNode::new_flex(
        vec![child(), child(), child()],
        ElementSelectors::default(),
        Interactions::default(),
    );

    let styled = parent
        .resolve_styles(&crate::vdom::domain::styling_bridge::StylePass::for_main_bar(&resolver));

    let StyledNode::Flex { children, .. } = styled else {
        panic!("a flex resolves to a styled flex");
    };
    let opacities: Vec<_> = children
        .iter()
        .map(|child| child.style().opacity().map(Opacity::value))
        .collect();
    assert_eq!(opacities, vec![Some(0.1), Some(0.5), Some(0.9)]);
}

/// A slider styled through its `fill` and `handle` parts.
const SLIDER_CSS: &str = ".vol { background-color: #101010; }
             .vol::fill { background-color: #00ff00; }
             .panel .vol::handle { background-color: #0000ff; width: 18px; }
             .other > handle { width: 5px; }";

/// The slider `class` of `value`, as `ui.slider` makes it.
fn slider(class: &str, value: f32) -> VNode {
    let bar = ProgressBar::new(ProgressValue::new(value).unwrap(), Orientation::Horizontal)
        .into_slider(SliderSpec::default());
    VNode::new_progress(
        bar,
        ElementSelectors::new(Some(ClassNameList::parse(class).unwrap()), None),
        Interactions::default(),
    )
}

/// The slider `styled` has, and the node's own style.
fn slider_of(styled: &StyledNode) -> (&StyledSlider, &ComputedStyle) {
    let StyledNode::Progress {
        slider: Some(slider),
        style,
        ..
    } = styled
    else {
        panic!("a slider resolves to a styled slider: {styled:?}");
    };
    (slider, style)
}

#[test]
fn test_a_slider_part_is_styled_by_its_pseudo_element_and_not_the_slider() {
    let resolver = CompositeStyleResolver::new(vec![parse("test", SLIDER_CSS)]);
    let pass = StylePass::for_main_bar(&resolver);
    let styled = slider("vol", 0.5).resolve_styles(&pass);
    let (slider, track) = slider_of(&styled);
    assert!(track.background().is_some(), "the track keeps its own rule");
    assert!(slider.fill().background().is_some());
    assert_ne!(slider.fill().background(), track.background());
    assert!(
        slider.handle().background().is_none(),
        "`.panel .vol::handle` does not match a slider outside `.panel`"
    );
    assert!(slider.handle().width().is_none());
}

#[test]
fn test_a_part_rule_follows_the_ancestors_of_the_slider() {
    let resolver = CompositeStyleResolver::new(vec![parse("test", SLIDER_CSS)]);
    let pass = StylePass::for_main_bar(&resolver);
    let panel = VNode::new_flex(
        vec![slider("vol", 0.5)],
        ElementSelectors::new(Some(ClassNameList::parse("panel").unwrap()), None),
        Interactions::default(),
    );
    let StyledNode::Flex { children, .. } = panel.resolve_styles(&pass) else {
        panic!("a flex resolves to a styled flex");
    };
    let (slider, _) = slider_of(children.first().unwrap());
    assert!(slider.handle().background().is_some());
    assert_eq!(slider.handle().width(), Some(CssLength::Pixels(18.0)));
}

#[test]
fn test_a_part_is_also_a_child_element_selector() {
    let resolver = CompositeStyleResolver::new(vec![parse("test", SLIDER_CSS)]);
    let pass = StylePass::for_main_bar(&resolver);
    let styled = slider("other", 0.5).resolve_styles(&pass);
    let (slider, _) = slider_of(&styled);
    assert_eq!(slider.handle().width(), Some(CssLength::Pixels(5.0)));
}

/// A press on the root node with the pointer dragging to `fraction` of the range.
fn dragging(fraction: f32) -> InteractionContext {
    let root = NodeRef::new(Vec::new(), NodePath::root_in(SurfaceSpace::Bar));
    InteractionContext::new(
        InteractedNodes::new(None, Some(root), None),
        MonitorFocus::from(false),
    )
    .with_dragged_fraction(Some(fraction))
}

/// How full the progress node `styled` is.
fn fill_of(styled: &StyledNode) -> f32 {
    let StyledNode::Progress { value, .. } = styled else {
        panic!("a progress node");
    };
    value.value()
}

#[test]
fn test_a_pressed_slider_shows_the_dragged_value_instead_of_its_own() {
    let resolver = CompositeStyleResolver::new(vec![parse("test", SLIDER_CSS)]);
    let context = dragging(0.8);
    let pass = StylePass::for_main_bar(&resolver).with_interaction(Some(&context));
    let styled = slider("vol", 0.2).resolve_styles(&pass);
    assert!((fill_of(&styled) - 0.8).abs() < 1e-6);
    let still = StylePass::for_main_bar(&resolver);
    assert!((fill_of(&slider("vol", 0.2).resolve_styles(&still)) - 0.2).abs() < 1e-6);
}

#[test]
fn test_the_dragged_value_only_reaches_the_pressed_slider() {
    let resolver = CompositeStyleResolver::new(vec![parse("test", SLIDER_CSS)]);
    let context = dragging(0.8);
    let pass = StylePass::for_main_bar(&resolver).with_interaction(Some(&context));
    let plain = VNode::new_progress(
        ProgressBar::new(ProgressValue::new(0.2).unwrap(), Orientation::Horizontal),
        ElementSelectors::default(),
        Interactions::default(),
    );
    assert!((fill_of(&plain.resolve_styles(&pass)) - 0.2).abs() < 1e-6);
    let beside = VNode::new_flex(
        vec![slider("vol", 0.2), slider("vol", 0.4)],
        ElementSelectors::default(),
        Interactions::default(),
    );
    let StyledNode::Flex { children, .. } = beside.resolve_styles(&pass) else {
        panic!("a flex resolves to a styled flex");
    };
    let fills: Vec<f32> = children.iter().map(fill_of).collect();
    assert!((fills.first().unwrap() - 0.2).abs() < 1e-6);
    assert!((&fills[1] - 0.4).abs() < 1e-6);
}
