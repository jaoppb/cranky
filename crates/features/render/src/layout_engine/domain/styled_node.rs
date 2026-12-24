//! The styled node tree that a layout pass consumes.

use super::popup::{StyledPanel, StyledPopup};
use super::styled_slider::StyledSlider;
use crate::styling::domain::{ComputedStyle, Orientation, ProgressValue};
use crate::vdom::domain::{ClickHandlers, NodeKey, NodePath, TextContent, UiAction};
use cranky_primitives::geometry::Size;
use cranky_primitives::{BinaryData, ModuleKey, ModuleOptions};

/// An element node with its CSS resolved but no geometry yet; the input to a layout pass.
#[derive(Debug, Clone, PartialEq)]
pub enum StyledNode {
    /// Flexbox container.
    Flex {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Child nodes in document order.
        children: Vec<Self>,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Actions to run per pointer button when the node is clicked.
        on_click: Option<ClickHandlers>,
        /// Action to run on pointer motion over the node.
        on_hover: Option<UiAction>,
        /// Tree shown in a tooltip surface while the node is hovered.
        tooltip: Option<Box<Self>>,
        /// Popup shown anchored to this node while present in the tree.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present in the tree.
        panel: Option<StyledPanel>,
    },
    /// CSS grid container.
    Grid {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Child nodes in document order.
        children: Vec<Self>,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Actions to run per pointer button when the node is clicked.
        on_click: Option<ClickHandlers>,
        /// Action to run on pointer motion over the node.
        on_hover: Option<UiAction>,
        /// Tree shown in a tooltip surface while the node is hovered.
        tooltip: Option<Box<Self>>,
        /// Popup shown anchored to this node while present in the tree.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present in the tree.
        panel: Option<StyledPanel>,
    },
    /// Text leaf, sized by the text measurer.
    Text {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// The string to shape and draw.
        text: TextContent,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Actions to run per pointer button when the node is clicked.
        on_click: Option<ClickHandlers>,
        /// Action to run on pointer motion over the node.
        on_hover: Option<UiAction>,
        /// Tree shown in a tooltip surface while the node is hovered.
        tooltip: Option<Box<Self>>,
        /// Popup shown anchored to this node while present in the tree.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present in the tree.
        panel: Option<StyledPanel>,
    },
    /// Progress bar leaf, filled along `orientation` in proportion to `value`.
    Progress {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Fill fraction, 0.0 to 1.0.
        value: ProgressValue,
        /// Axis along which the bar fills.
        orientation: Orientation,
        /// Set when the bar is a slider: its range, call and the style of its parts.
        slider: Option<Box<StyledSlider>>,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Actions to run per pointer button when the node is clicked.
        on_click: Option<ClickHandlers>,
        /// Action to run on pointer motion over the node.
        on_hover: Option<UiAction>,
        /// Tree shown in a tooltip surface while the node is hovered.
        tooltip: Option<Box<Self>>,
        /// Popup shown anchored to this node while present in the tree.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present in the tree.
        panel: Option<StyledPanel>,
    },
    /// Plain box with no content, filled with its background, or its `color` if it has none, plus
    /// its border.
    Rect {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Actions to run per pointer button when the node is clicked.
        on_click: Option<ClickHandlers>,
        /// Action to run on pointer motion over the node.
        on_hover: Option<UiAction>,
        /// Tree shown in a tooltip surface while the node is hovered.
        tooltip: Option<Box<Self>>,
        /// Popup shown anchored to this node while present in the tree.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present in the tree.
        panel: Option<StyledPanel>,
    },
    /// Image leaf; it has no click or hover actions.
    Image {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Straight-alpha RGBA pixels, `pixel_size` in size.
        data: BinaryData,
        /// Size of `data` in pixels, before scaling to the laid-out box.
        pixel_size: Size,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Tree shown in a tooltip surface while the node is hovered.
        tooltip: Option<Box<Self>>,
        /// Popup shown anchored to this node while present in the tree.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present in the tree.
        panel: Option<StyledPanel>,
    },
    /// Embedded child module, sized from the size it last reported.
    Module {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Name and instance of the embedded child module.
        key: ModuleKey,
        /// Options passed to the embedded child module.
        options: ModuleOptions,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Actions to run per pointer button when the node is clicked.
        on_click: Option<ClickHandlers>,
        /// Action to run on pointer motion over the node.
        on_hover: Option<UiAction>,
        /// Tree shown in a tooltip surface while the node is hovered.
        tooltip: Option<Box<Self>>,
        /// Popup shown anchored to this node while present in the tree.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present in the tree.
        panel: Option<StyledPanel>,
    },
}

impl StyledNode {
    /// Positional path of this node within its surface's tree, whatever the variant.
    #[must_use]
    pub const fn path(&self) -> &NodePath {
        match self {
            Self::Flex { path, .. }
            | Self::Grid { path, .. }
            | Self::Text { path, .. }
            | Self::Progress { path, .. }
            | Self::Rect { path, .. }
            | Self::Image { path, .. }
            | Self::Module { path, .. } => path,
        }
    }

    /// Reconciliation identity set by the module script (`key = "..."` in
    /// the DSL), distinct from `path` (positional) and from `Module`'s own
    /// `key: ModuleKey`. `None` unless the element opted in.
    #[must_use]
    pub(crate) const fn node_key(&self) -> Option<&NodeKey> {
        match self {
            Self::Flex { node_key, .. }
            | Self::Grid { node_key, .. }
            | Self::Text { node_key, .. }
            | Self::Progress { node_key, .. }
            | Self::Rect { node_key, .. }
            | Self::Image { node_key, .. }
            | Self::Module { node_key, .. } => node_key.as_ref(),
        }
    }

    /// This node's children in document order, or an empty slice for a leaf variant.
    #[must_use]
    pub(crate) fn children(&self) -> &[Self] {
        match self {
            Self::Flex { children, .. } | Self::Grid { children, .. } => children,
            Self::Text { .. }
            | Self::Progress { .. }
            | Self::Rect { .. }
            | Self::Image { .. }
            | Self::Module { .. } => &[],
        }
    }

    #[must_use]
    pub(crate) const fn style(&self) -> &ComputedStyle {
        match self {
            Self::Flex { style, .. }
            | Self::Grid { style, .. }
            | Self::Text { style, .. }
            | Self::Progress { style, .. }
            | Self::Rect { style, .. }
            | Self::Image { style, .. }
            | Self::Module { style, .. } => style,
        }
    }

    /// The actions this node runs per pointer button, if it has any; an image has none.
    #[must_use]
    pub(crate) const fn on_click(&self) -> Option<&ClickHandlers> {
        match self {
            Self::Flex { on_click, .. }
            | Self::Grid { on_click, .. }
            | Self::Text { on_click, .. }
            | Self::Progress { on_click, .. }
            | Self::Rect { on_click, .. }
            | Self::Module { on_click, .. } => on_click.as_ref(),
            Self::Image { .. } => None,
        }
    }

    /// The action this node runs on pointer motion over it, if it has one; an image has none.
    #[must_use]
    pub(crate) const fn on_hover(&self) -> Option<&UiAction> {
        match self {
            Self::Flex { on_hover, .. }
            | Self::Grid { on_hover, .. }
            | Self::Text { on_hover, .. }
            | Self::Progress { on_hover, .. }
            | Self::Rect { on_hover, .. }
            | Self::Module { on_hover, .. } => on_hover.as_ref(),
            Self::Image { .. } => None,
        }
    }

    /// The tree shown in this node's tooltip while it is hovered, if it has one.
    #[must_use]
    pub fn tooltip(&self) -> Option<&Self> {
        match self {
            Self::Flex { tooltip, .. }
            | Self::Grid { tooltip, .. }
            | Self::Text { tooltip, .. }
            | Self::Progress { tooltip, .. }
            | Self::Rect { tooltip, .. }
            | Self::Image { tooltip, .. }
            | Self::Module { tooltip, .. } => tooltip.as_deref(),
        }
    }

    /// The popup this node opens, if it opens one.
    #[must_use]
    pub(crate) const fn popup(&self) -> Option<&StyledPopup> {
        match self {
            Self::Flex { popup, .. }
            | Self::Grid { popup, .. }
            | Self::Text { popup, .. }
            | Self::Progress { popup, .. }
            | Self::Rect { popup, .. }
            | Self::Image { popup, .. }
            | Self::Module { popup, .. } => popup.as_ref(),
        }
    }

    /// The panel this node opens, if it opens one.
    #[must_use]
    pub(crate) const fn panel(&self) -> Option<&StyledPanel> {
        match self {
            Self::Flex { panel, .. }
            | Self::Grid { panel, .. }
            | Self::Text { panel, .. }
            | Self::Progress { panel, .. }
            | Self::Rect { panel, .. }
            | Self::Image { panel, .. }
            | Self::Module { panel, .. } => panel.as_ref(),
        }
    }
}
