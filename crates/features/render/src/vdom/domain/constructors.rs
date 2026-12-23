//! The attributes every element kind shares, split by what reads them.
//!
//! Also the payloads of the progress and image kinds, and the constructors that build a `VNode` of
//! each kind with a fresh `NodeId`, no key and no popup or panel.
use super::identifier::NodeId;
use super::kind::{ModuleParams, VNodeKind};
use super::slider::SliderSpec;
use super::tag::TextContent;
use super::vnode::VNode;
use crate::styling::domain::{ClassNameList, ElementId, Orientation, ProgressValue};
use crate::vdom::domain::{ClickHandlers, UiAction};
use cranky_images::domain::source::ImageSrc;
use cranky_primitives::BinaryData;
use cranky_primitives::geometry::Size;

/// What CSS selects an element by besides its tag: its classes and its id, each absent when the
/// script set none.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ElementSelectors {
    class: Option<ClassNameList>,
    id: Option<ElementId>,
}

impl ElementSelectors {
    /// Selects the element by `class` and `id`, each when given.
    #[must_use]
    pub const fn new(class: Option<ClassNameList>, id: Option<ElementId>) -> Self {
        Self { class, id }
    }
}

/// How an element reacts to the pointer: the actions a click (per button) and a hover run, and
/// the tooltip shown while it is hovered, each absent when the script set none.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Interactions {
    on_click: Option<ClickHandlers>,
    on_hover: Option<UiAction>,
    on_scroll: Option<UiAction>,
    tooltip: Option<Box<VNode>>,
}

impl Interactions {
    /// Reacts with `on_click` and `on_hover`, and shows `tooltip`, each when given.
    #[must_use]
    pub const fn new(
        on_click: Option<ClickHandlers>,
        on_hover: Option<UiAction>,
        tooltip: Option<Box<VNode>>,
    ) -> Self {
        Self {
            on_click,
            on_hover,
            on_scroll: None,
            tooltip,
        }
    }

    /// These interactions also running `action` on a scroll.
    #[must_use]
    pub fn with_scroll(mut self, action: Option<UiAction>) -> Self {
        self.on_scroll = action;
        self
    }

    /// The tooltip alone, for an element kind that reacts to no click or hover (an image).
    #[must_use]
    pub fn into_tooltip(self) -> Option<Box<VNode>> {
        self.tooltip
    }
}

/// What a progress bar shows: how full it is and the axis it fills along, and for a slider its range
/// and what it calls on a change.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressBar {
    value: ProgressValue,
    orientation: Orientation,
    slider: Option<SliderSpec>,
}

impl ProgressBar {
    /// A progress bar's value and orientation.
    #[must_use]
    pub const fn new(value: ProgressValue, orientation: Orientation) -> Self {
        Self {
            value,
            orientation,
            slider: None,
        }
    }

    /// This bar as a slider described by `spec`.
    #[must_use]
    pub fn into_slider(self, spec: SliderSpec) -> Self {
        Self {
            slider: Some(spec),
            ..self
        }
    }
}

/// An image element's picture: the RGBA pixels and their size, or the source to load them from.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageContent {
    data: BinaryData,
    pixel_size: Size,
    src: Option<ImageSrc>,
    fallback: Option<Box<VNode>>,
}

impl ImageContent {
    /// An image of `pixel_size` from RGBA `data`.
    #[must_use]
    pub fn new(data: impl Into<BinaryData>, pixel_size: Size) -> Self {
        Self {
            data: data.into(),
            pixel_size,
            src: None,
            fallback: None,
        }
    }

    /// An image loaded from `src`: it has no pixels until the render pipeline resolves it.
    #[must_use]
    pub fn from_src(src: ImageSrc) -> Self {
        Self {
            data: BinaryData::default(),
            pixel_size: Size::new(0, 0),
            src: Some(src),
            fallback: None,
        }
    }

    /// This image drawing `fallback` in its place while its source has no picture to show.
    #[must_use]
    pub fn with_fallback(mut self, fallback: VNode) -> Self {
        self.fallback = Some(Box::new(fallback));
        self
    }
}

impl VNode {
    /// A node of `kind` with `selectors` and `interactions`, a fresh `NodeId`, no key and no popup
    /// or panel.
    fn from_kind(kind: VNodeKind, selectors: ElementSelectors, interactions: Interactions) -> Self {
        Self {
            node_id: NodeId::new(),
            key: None,
            id: selectors.id,
            class: selectors.class,
            on_click: interactions.on_click,
            on_hover: interactions.on_hover,
            on_scroll: interactions.on_scroll,
            tooltip: interactions.tooltip,
            popup: None,
            panel: None,
            kind,
        }
    }

    /// Builds a flex container node, with a fresh `NodeId`, no key and no popup or panel.
    #[must_use]
    pub fn new_flex(
        children: Vec<Self>,
        selectors: ElementSelectors,
        interactions: Interactions,
    ) -> Self {
        Self::from_kind(VNodeKind::Flex { children }, selectors, interactions)
    }

    /// A grid with `children`.
    #[must_use]
    pub fn new_grid(
        children: Vec<Self>,
        selectors: ElementSelectors,
        interactions: Interactions,
    ) -> Self {
        Self::from_kind(VNodeKind::Grid { children }, selectors, interactions)
    }

    /// Builds a text node, with a fresh `NodeId`, no key and no popup or panel.
    #[must_use]
    pub fn new_text(
        text: TextContent,
        selectors: ElementSelectors,
        interactions: Interactions,
    ) -> Self {
        Self::from_kind(VNodeKind::Text { text }, selectors, interactions)
    }

    /// A progress bar of `value` in `orientation`.
    #[must_use]
    pub fn new_progress(
        bar: ProgressBar,
        selectors: ElementSelectors,
        interactions: Interactions,
    ) -> Self {
        let kind = VNodeKind::Progress {
            value: bar.value,
            orientation: bar.orientation,
            slider: bar.slider,
        };
        Self::from_kind(kind, selectors, interactions)
    }

    /// An empty rect.
    #[must_use]
    pub fn new_rect(selectors: ElementSelectors, interactions: Interactions) -> Self {
        Self::from_kind(VNodeKind::Rect, selectors, interactions)
    }

    /// An image reacts to no click or hover, so it takes only a tooltip.
    #[must_use]
    pub fn new_image(
        image: ImageContent,
        selectors: ElementSelectors,
        tooltip: Option<Box<Self>>,
    ) -> Self {
        let kind = VNodeKind::Image {
            data: image.data,
            pixel_size: image.pixel_size,
            src: image.src,
            fallback: image.fallback,
        };
        Self::from_kind(kind, selectors, Interactions::new(None, None, tooltip))
    }

    /// An embedded child module.
    #[must_use]
    pub fn new_module(
        params: ModuleParams,
        selectors: ElementSelectors,
        interactions: Interactions,
    ) -> Self {
        let (name, instance_id, options) = params.into_parts();
        let kind = VNodeKind::Module {
            name,
            instance_id,
            options,
        };
        Self::from_kind(kind, selectors, interactions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styling::domain::{ClassNameList, ElementId, Orientation, ProgressValue};
    use crate::vdom::domain::{ClickHandlers, UiAction};
    use cranky_events::core::PointerButton;
    use cranky_primitives::BinaryData;
    use cranky_primitives::geometry::Size;
    use cranky_primitives::{DynamicValue, ModuleInstanceId, ModuleName, ModuleOptions};
    use std::collections::HashMap;

    fn class(label: &str) -> ClassNameList {
        ClassNameList::parse(&format!("{label}-class")).unwrap()
    }

    fn element_id(label: &str) -> ElementId {
        ElementId::new(format!("{label}-id")).unwrap()
    }

    fn on_click(label: &str) -> ClickHandlers {
        let mut handlers = ClickHandlers::new();
        handlers.insert(
            PointerButton::Right,
            UiAction::Exec(format!("{label}-click")),
        );
        handlers
    }

    fn on_hover(label: &str) -> UiAction {
        UiAction::Exec(format!("{label}-hover"))
    }

    fn tooltip(label: &str) -> Box<VNode> {
        Box::new(VNode::new_text(
            TextContent::new(format!("{label}-tip")),
            ElementSelectors::default(),
            Interactions::default(),
        ))
    }

    /// The class and id made from `label`.
    fn selectors(label: &str) -> ElementSelectors {
        ElementSelectors::new(Some(class(label)), Some(element_id(label)))
    }

    /// The click, hover and tooltip made from `label`.
    fn interactions(label: &str) -> Interactions {
        Interactions::new(
            Some(on_click(label)),
            Some(on_hover(label)),
            Some(tooltip(label)),
        )
    }

    /// Asserts `node` carries the class, id and tooltip made from `label`, and its click and
    /// hover handlers when `handlers` names it.
    fn assert_attributes(node: &VNode, label: &str, handlers: Option<&str>) {
        assert_eq!(node.class_names(), Some(&class(label)));
        assert_eq!(node.element_id(), Some(&element_id(label)));
        assert_eq!(node.on_click().cloned(), handlers.map(on_click));
        assert_eq!(node.on_hover().cloned(), handlers.map(on_hover));
        assert_eq!(node.tooltip().map(VNode::kind), Some(tooltip(label).kind()));
        assert_eq!((node.key(), node.popup(), node.panel()), (None, None, None));
    }

    #[test]
    fn test_container_constructors_keep_each_attribute_in_place() {
        let child = VNode::new_rect(ElementSelectors::default(), Interactions::default());
        let flex = VNode::new_flex(vec![child.clone()], selectors("flex"), interactions("flex"));
        assert_attributes(&flex, "flex", Some("flex"));
        assert_eq!(
            flex.kind(),
            &VNodeKind::Flex {
                children: vec![child.clone()]
            }
        );

        let grid = VNode::new_grid(
            vec![child.clone(), child],
            selectors("grid"),
            interactions("grid"),
        );
        assert_attributes(&grid, "grid", Some("grid"));
        assert_eq!(grid.children().len(), 2);
        assert!(matches!(grid.kind(), VNodeKind::Grid { .. }));
    }

    #[test]
    fn test_leaf_constructors_keep_each_attribute_in_place() {
        let hello = TextContent::new("hello".to_string());
        let text = VNode::new_text(hello.clone(), selectors("text"), interactions("text"));
        assert_attributes(&text, "text", Some("text"));
        assert_eq!(text.kind(), &VNodeKind::Text { text: hello });

        let value = ProgressValue::new(0.3).unwrap();
        let bar = ProgressBar::new(value, Orientation::Vertical);
        let progress = VNode::new_progress(bar, selectors("bar"), interactions("bar"));
        assert_attributes(&progress, "bar", Some("bar"));
        let orientation = Orientation::Vertical;
        assert_eq!(
            progress.kind(),
            &VNodeKind::Progress {
                value,
                orientation,
                slider: None
            }
        );

        let rect = VNode::new_rect(selectors("rect"), interactions("rect"));
        assert_attributes(&rect, "rect", Some("rect"));
        assert_eq!(rect.kind(), &VNodeKind::Rect);
    }

    #[test]
    fn test_image_constructor_keeps_each_attribute_in_place() {
        let image_content = ImageContent::new(vec![1, 2, 3, 4], Size::new(1, 1));
        let image = VNode::new_image(image_content, selectors("icon"), Some(tooltip("icon")));
        assert_attributes(&image, "icon", None);
        let data = BinaryData::new(vec![1, 2, 3, 4]);
        let pixel_size = Size::new(1, 1);
        let src = None;
        let expected = VNodeKind::Image {
            data,
            pixel_size,
            src,
            fallback: None,
        };
        assert_eq!(image.kind(), &expected);
    }

    #[test]
    fn test_image_from_src_has_no_pixels_and_keeps_the_source() {
        let src = ImageSrc::new("/cover.png");
        let image = VNode::new_image(
            ImageContent::from_src(src.clone()),
            selectors("cover"),
            None,
        );
        let expected = VNodeKind::Image {
            data: BinaryData::default(),
            pixel_size: Size::new(0, 0),
            src: Some(src),
            fallback: None,
        };
        assert_eq!(image.kind(), &expected);
    }

    #[test]
    fn test_module_constructor_keeps_each_attribute_in_place() {
        let options = ModuleOptions::new(HashMap::from([(
            "format".to_string(),
            DynamicValue::String("%H".to_string()),
        )]));
        let (name, instance_id) = (
            ModuleName::new("clock"),
            Some(ModuleInstanceId::new("left")),
        );
        let params = ModuleParams::new(name.clone(), instance_id.clone(), options.clone());
        let module = VNode::new_module(params, selectors("clock"), interactions("clock"));
        assert_attributes(&module, "clock", Some("clock"));
        let expected = VNodeKind::Module {
            name,
            instance_id,
            options,
        };
        assert_eq!(module.kind(), &expected);
    }
}
