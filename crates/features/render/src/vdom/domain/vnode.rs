//! `VNode`, one node of the tree a module's `render()` returns, and its accessors.
use super::action::{ClickHandlers, UiAction};
use super::identifier::{KeyedTree, NodeId, NodeKey};
use super::kind::VNodeKind;
use super::tag::NodeTag;
use crate::styling::domain::identifiers::deserialize_lenient_classes;
use crate::styling::domain::{ClassNameList, ElementId};
use serde::Deserialize;

/// One node of the tree a module's `render()` returns: its kind, key, CSS id and classes, click and
/// hover actions, and any tooltip, popup or panel it opens.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct VNode {
    #[serde(skip_deserializing, default = "NodeId::new")]
    pub(crate) node_id: NodeId,
    #[serde(default)]
    pub(crate) key: Option<NodeKey>,
    #[serde(default)]
    pub(crate) id: Option<ElementId>,
    #[serde(default, deserialize_with = "deserialize_lenient_classes")]
    pub(crate) class: Option<ClassNameList>,
    #[serde(default)]
    pub(crate) on_click: Option<ClickHandlers>,
    #[serde(default)]
    pub(crate) on_hover: Option<UiAction>,
    #[serde(default)]
    pub(crate) on_scroll: Option<UiAction>,
    #[serde(default)]
    pub(crate) tooltip: Option<Box<Self>>,
    #[serde(default)]
    pub(crate) popup: Option<super::floating::PopupSpec>,
    #[serde(default)]
    pub(crate) panel: Option<super::floating::PanelSpec>,
    #[serde(flatten)]
    pub(crate) kind: VNodeKind,
}

impl VNode {
    #[must_use]
    pub(crate) const fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The key the differ matches the node by, if it has one.
    #[must_use]
    pub const fn key(&self) -> Option<&NodeKey> {
        self.key.as_ref()
    }

    /// Sets the key that identifies this node among its siblings across renders, so keyed children
    /// can reorder without losing interaction state.
    #[must_use]
    pub fn with_key(mut self, key: NodeKey) -> Self {
        self.key = Some(key);
        self
    }

    /// The element id a style sheet can select by, if any.
    #[must_use]
    pub const fn element_id(&self) -> Option<&ElementId> {
        self.id.as_ref()
    }

    /// The classes a style sheet can select by, if any.
    #[must_use]
    pub const fn class_names(&self) -> Option<&ClassNameList> {
        self.class.as_ref()
    }

    /// The actions the node runs on a click, if any.
    #[must_use]
    pub const fn on_click(&self) -> Option<&ClickHandlers> {
        self.on_click.as_ref()
    }

    /// The action the node runs on hover, if any.
    #[must_use]
    pub const fn on_hover(&self) -> Option<&UiAction> {
        self.on_hover.as_ref()
    }

    /// The action the node runs on a scroll, if any.
    #[must_use]
    pub const fn on_scroll(&self) -> Option<&UiAction> {
        self.on_scroll.as_ref()
    }

    /// The node shown as a tooltip while this one is hovered, if any.
    #[must_use]
    pub fn tooltip(&self) -> Option<&Self> {
        self.tooltip.as_deref()
    }

    /// The popup the node opens, if any.
    #[must_use]
    pub const fn popup(&self) -> Option<&super::floating::PopupSpec> {
        self.popup.as_ref()
    }

    /// This node showing `tooltip` while hovered.
    #[must_use]
    pub fn with_tooltip(mut self, tooltip: Box<Self>) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// This node opening `popup` when triggered.
    #[must_use]
    pub fn with_popup(mut self, popup: super::floating::PopupSpec) -> Self {
        self.popup = Some(popup);
        self
    }

    /// The panel the node opens, if any.
    #[must_use]
    pub const fn panel(&self) -> Option<&super::floating::PanelSpec> {
        self.panel.as_ref()
    }

    /// This node opening `panel` when triggered.
    #[must_use]
    pub fn with_panel(mut self, panel: super::floating::PanelSpec) -> Self {
        self.panel = Some(panel);
        self
    }

    /// The kind of element the node is.
    #[must_use]
    pub const fn tag(&self) -> NodeTag {
        match &self.kind {
            VNodeKind::Flex { .. } => NodeTag::Flex,
            VNodeKind::Grid { .. } => NodeTag::Grid,
            VNodeKind::Text { .. } => NodeTag::Text,
            VNodeKind::Progress {
                slider: Some(_), ..
            } => NodeTag::Slider,
            VNodeKind::Progress { .. } => NodeTag::Progress,
            VNodeKind::Rect => NodeTag::Rect,
            VNodeKind::Image { .. } => NodeTag::Image,
            VNodeKind::Module { .. } => NodeTag::Module,
        }
    }

    /// What the node is, with its children, text or content.
    #[must_use]
    pub const fn kind(&self) -> &VNodeKind {
        &self.kind
    }

    /// The node's children, empty unless it is a container.
    #[must_use]
    pub const fn children(&self) -> &[Self] {
        match &self.kind {
            VNodeKind::Flex { children } | VNodeKind::Grid { children } => children.as_slice(),
            _ => &[],
        }
    }

    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        match &self.kind {
            VNodeKind::Flex { children } | VNodeKind::Grid { children } => children.is_empty(),
            VNodeKind::Text { text } => text.as_str().trim().is_empty(),
            _ => false,
        }
    }
}

impl KeyedTree for VNode {
    fn children(&self) -> &[Self] {
        Self::children(self)
    }

    fn node_key(&self) -> Option<&NodeKey> {
        self.key()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tag::TextContent;
    use super::*;
    use crate::vdom::domain::{ElementSelectors, ImageContent, Interactions};
    use cranky_primitives::geometry::Size;
    use cranky_primitives::{ModuleInstanceId, ModuleName, ModuleOptions};
    use std::collections::HashMap;

    #[test]
    fn test_vnode_constructors_and_accessors() {
        let text_node = VNode::new_text(
            TextContent::new("clock".to_string()),
            ElementSelectors::default(),
            Interactions::default(),
        );
        assert_eq!(text_node.tag(), NodeTag::Text);
        assert!(text_node.tag().is_leaf());
        assert_eq!(text_node.children().len(), 0);

        let flex_node = VNode::new_flex(
            vec![text_node],
            ElementSelectors::default(),
            Interactions::default(),
        );
        assert_eq!(flex_node.tag(), NodeTag::Flex);
        assert!(flex_node.tag().is_container());
        assert_eq!(flex_node.children().len(), 1);
        assert_eq!(flex_node.children()[0].tag(), NodeTag::Text);
    }

    #[test]
    fn test_vnode_serde_deserialization() {
        let json = r#"{
            "type": "flex",
            "key": "main_bar",
            "children": [
                {
                    "type": "text",
                    "text": "12:00"
                }
            ]
        }"#;

        let node: VNode = serde_json::from_str(json).expect("Deserialization failed");
        assert_eq!(node.tag(), NodeTag::Flex);
        assert_eq!(node.key().unwrap().as_str(), "main_bar");
        assert_eq!(node.children().len(), 1);
        assert_eq!(node.children()[0].tag(), NodeTag::Text);
    }

    #[test]
    fn test_vnode_ignores_deserialized_node_id() {
        let fake_uuid = "00000000-0000-0000-0000-000000000000";
        let json = format!(
            r#"{{
            "type": "text",
            "text": "test",
            "node_id": "{fake_uuid}"
        }}"#
        );

        let node: VNode = serde_json::from_str(&json).expect("Deserialization failed");
        assert_ne!(node.node_id().to_string(), fake_uuid);
    }

    /// A `clock` module node built with the constructor, instance `h1`, formatting `%H:%M`.
    fn clock_module_node() -> VNode {
        let opts = ModuleOptions::new(HashMap::from([(
            "format".to_string(),
            cranky_primitives::DynamicValue::from("%H:%M"),
        )]));
        let params = crate::vdom::domain::ModuleParams::new(
            ModuleName::new("clock"),
            Some(ModuleInstanceId::new("h1")),
            opts,
        );
        VNode::new_module(params, ElementSelectors::default(), Interactions::default())
    }

    #[test]
    fn test_vnode_module_serde_and_constructor() {
        assert_eq!(clock_module_node().tag(), NodeTag::Module);

        let json = r#"{
            "type": "module", "name": "clock", "instance_id": "h1",
            "options": { "format": "%H:%M:%S" }
        }"#;
        let deserialized: VNode = serde_json::from_str(json).expect("Deserialization failed");
        assert_eq!(deserialized.tag(), NodeTag::Module);
        let VNodeKind::Module {
            name,
            instance_id,
            options,
        } = deserialized.kind()
        else {
            panic!("Expected VNodeKind::Module");
        };
        let instance = instance_id.as_ref().map(ModuleInstanceId::as_str);
        let format = options.get("format").and_then(|value| value.as_str());
        assert_eq!(
            (name.as_str(), instance, format),
            ("clock", Some("h1"), Some("%H:%M:%S"))
        );
    }

    #[test]
    fn test_vnode_image_debug_omission() {
        let node = VNode::new_image(
            ImageContent::new(vec![1, 2, 3, 4, 5, 6, 7, 8], Size::new(2, 1)),
            ElementSelectors::default(),
            None,
        );
        let debug_str = format!("{node:?}");
        assert!(debug_str.contains("<Binary Data (8 bytes)>"));
        assert!(!debug_str.contains("1, 2, 3, 4"));
    }

    #[test]
    fn test_vnode_is_empty() {
        let empty_flex =
            VNode::new_flex(vec![], ElementSelectors::default(), Interactions::default());
        assert!(empty_flex.is_empty());

        let empty_text = VNode::new_text(
            TextContent::new("   ".to_string()),
            ElementSelectors::default(),
            Interactions::default(),
        );
        assert!(empty_text.is_empty());

        let non_empty_text = VNode::new_text(
            TextContent::new("hello".to_string()),
            ElementSelectors::default(),
            Interactions::default(),
        );
        assert!(!non_empty_text.is_empty());

        let non_empty_flex = VNode::new_flex(
            vec![non_empty_text],
            ElementSelectors::default(),
            Interactions::default(),
        );
        assert!(!non_empty_flex.is_empty());
    }

    #[test]
    fn test_grid_json_deserialization() {
        let json = r#"{
            "type": "grid",
            "children": [
                { "type": "text", "text": "Cell 1" }
            ]
        }"#;
        let node: VNode = serde_json::from_str(json).unwrap();
        assert_eq!(node.tag(), NodeTag::Grid);
        assert_eq!(node.children().len(), 1);
    }
}
