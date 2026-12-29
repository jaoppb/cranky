//! The laid-out node tree that painting and pointer hit-testing work on.

use super::layout_root::GrowthAxis;
use super::popup::{StyledPanel, StyledPopup};
use super::styled_node::StyledNode;
use super::styled_slider::StyledSlider;
use crate::styling::domain::{ComputedStyle, Orientation, ProgressValue};
use crate::vdom::domain::{ClickHandlers, KeyedTree, NodeKey, NodePath, TextContent, UiAction};
use cranky_primitives::geometry::{Rect, Size};
use cranky_primitives::numeric::f32_to_u32;
use cranky_primitives::{BinaryData, ModuleKey, ModuleOptions};

/// A laid-out node: a `StyledNode` with its position and size resolved, ready to paint and
/// hit-test.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderNode {
    /// Flexbox container, positioned with its children.
    Flex {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Laid-out box in logical pixels, already offset by the pass's start position.
        rect: Rect,
        /// Child nodes in document order.
        children: Vec<Self>,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Actions to run per pointer button when the node is clicked.
        on_click: Option<ClickHandlers>,
        /// Action to run on pointer motion over the node.
        on_hover: Option<UiAction>,
        /// Tree shown in a tooltip surface while the node is hovered, not yet laid out.
        tooltip: Option<Box<StyledNode>>,
        /// Popup shown anchored to this node while present, its content not yet laid out.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present, its content not yet laid out.
        panel: Option<StyledPanel>,
    },
    /// CSS grid container, positioned with its children.
    Grid {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Laid-out box in logical pixels, already offset by the pass's start position.
        rect: Rect,
        /// Child nodes in document order.
        children: Vec<Self>,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Actions to run per pointer button when the node is clicked.
        on_click: Option<ClickHandlers>,
        /// Action to run on pointer motion over the node.
        on_hover: Option<UiAction>,
        /// Tree shown in a tooltip surface while the node is hovered, not yet laid out.
        tooltip: Option<Box<StyledNode>>,
        /// Popup shown anchored to this node while present, its content not yet laid out.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present, its content not yet laid out.
        panel: Option<StyledPanel>,
    },
    /// Text leaf, sized by the text measurer.
    Text {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Laid-out box in logical pixels, already offset by the pass's start position.
        rect: Rect,
        /// The string to shape and draw.
        text: TextContent,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Actions to run per pointer button when the node is clicked.
        on_click: Option<ClickHandlers>,
        /// Action to run on pointer motion over the node.
        on_hover: Option<UiAction>,
        /// Tree shown in a tooltip surface while the node is hovered, not yet laid out.
        tooltip: Option<Box<StyledNode>>,
        /// Popup shown anchored to this node while present, its content not yet laid out.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present, its content not yet laid out.
        panel: Option<StyledPanel>,
    },
    /// Progress bar leaf, filled along `orientation` in proportion to `value`.
    Progress {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Laid-out box in logical pixels, already offset by the pass's start position.
        rect: Rect,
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
        /// Tree shown in a tooltip surface while the node is hovered, not yet laid out.
        tooltip: Option<Box<StyledNode>>,
        /// Popup shown anchored to this node while present, its content not yet laid out.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present, its content not yet laid out.
        panel: Option<StyledPanel>,
    },
    /// Plain box filled with its background, or its `color` if it has none, plus its border.
    Rect {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Laid-out box in logical pixels, already offset by the pass's start position.
        rect: Rect,
        /// Resolved CSS for this node.
        style: ComputedStyle,
        /// Actions to run per pointer button when the node is clicked.
        on_click: Option<ClickHandlers>,
        /// Action to run on pointer motion over the node.
        on_hover: Option<UiAction>,
        /// Tree shown in a tooltip surface while the node is hovered, not yet laid out.
        tooltip: Option<Box<StyledNode>>,
        /// Popup shown anchored to this node while present, its content not yet laid out.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present, its content not yet laid out.
        panel: Option<StyledPanel>,
    },
    /// Image leaf; it has no click or hover actions.
    Image {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Laid-out box in logical pixels, already offset by the pass's start position.
        rect: Rect,
        /// Straight-alpha RGBA pixels, `pixel_size` in size.
        data: BinaryData,
        /// Size of `data` in pixels; the image is scaled to the laid-out box.
        pixel_size: Size,
        /// Resolved CSS for this node: how the picture is fitted and how its corners are clipped.
        style: ComputedStyle,
        /// Tree shown in a tooltip surface while the node is hovered, not yet laid out.
        tooltip: Option<Box<StyledNode>>,
        /// Popup shown anchored to this node while present, its content not yet laid out.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present, its content not yet laid out.
        panel: Option<StyledPanel>,
    },
    /// Box reserved for an embedded child module; only its background and border paint here.
    Module {
        /// Positional path of this node within its surface's tree.
        path: NodePath,
        /// Script-set reconciliation key, if the element opted in.
        node_key: Option<NodeKey>,
        /// Laid-out box in logical pixels, already offset by the pass's start position.
        rect: Rect,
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
        /// Tree shown in a tooltip surface while the node is hovered, not yet laid out.
        tooltip: Option<Box<StyledNode>>,
        /// Popup shown anchored to this node while present, its content not yet laid out.
        popup: Option<StyledPopup>,
        /// Layer-shell panel shown while present, its content not yet laid out.
        panel: Option<StyledPanel>,
    },
}

impl RenderNode {
    /// Where the node sits in its tree.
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

    /// The reconciliation identity carried over from the `StyledNode` this
    /// was built from — see `StyledNode::node_key`. Pointer hit-testing uses
    /// this to remember hover/active/focus by identity rather than by
    /// position.
    #[must_use]
    pub const fn node_key(&self) -> Option<&NodeKey> {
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

    /// How far this root's box reaches past its pinned size on `axis` when it grows there, in
    /// whole pixels: its border and padding under `box-sizing: content-box`, else nothing.
    #[must_use]
    pub fn overhang(&self, axis: GrowthAxis) -> u32 {
        let (across, down) = self.style().outside_declared_size();
        let outside = match axis {
            GrowthAxis::Width => across,
            GrowthAxis::Height => down,
        };
        f32_to_u32(outside.ceil())
    }

    /// The resolved style of the node.
    #[must_use]
    pub const fn style(&self) -> &ComputedStyle {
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

    /// The rect the node occupies.
    #[must_use]
    pub const fn rect(&self) -> Rect {
        match self {
            Self::Flex { rect, .. }
            | Self::Grid { rect, .. }
            | Self::Text { rect, .. }
            | Self::Progress { rect, .. }
            | Self::Rect { rect, .. }
            | Self::Image { rect, .. }
            | Self::Module { rect, .. } => *rect,
        }
    }
}

/// A slider as the pointer sees it: where its track is, which way it runs, how far along it the
/// value is and what it asks of the runtime.
#[derive(Debug, Clone, Copy)]
pub struct SliderView<'a> {
    rect: Rect,
    orientation: Orientation,
    fraction: f32,
    slider: &'a StyledSlider,
}

impl<'a> SliderView<'a> {
    /// The laid-out track.
    #[must_use]
    pub const fn rect(&self) -> Rect {
        self.rect
    }

    /// The direction the slider runs in.
    #[must_use]
    pub const fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// How far along its range the value is, 0 to 1.
    #[must_use]
    pub const fn fraction(&self) -> f32 {
        self.fraction
    }

    /// The range and the call of the slider.
    #[must_use]
    pub const fn spec(&self) -> &'a crate::vdom::domain::SliderSpec {
        self.slider.spec()
    }
}

impl RenderNode {
    /// The slider this node is, if it is one.
    #[must_use]
    pub fn slider(&self) -> Option<SliderView<'_>> {
        let Self::Progress {
            rect,
            value,
            orientation,
            slider: Some(slider),
            ..
        } = self
        else {
            return None;
        };
        Some(SliderView {
            rect: *rect,
            orientation: *orientation,
            fraction: value.value(),
            slider,
        })
    }

    /// This node's children, in order, or an empty slice for a leaf variant.
    #[must_use]
    pub fn children(&self) -> &[Self] {
        match self {
            Self::Flex { children, .. } | Self::Grid { children, .. } => children,
            _ => &[],
        }
    }

    /// The actions the node runs on a click, if any.
    #[must_use]
    pub const fn on_click(&self) -> Option<&ClickHandlers> {
        match self {
            Self::Text { on_click, .. }
            | Self::Flex { on_click, .. }
            | Self::Grid { on_click, .. }
            | Self::Progress { on_click, .. }
            | Self::Rect { on_click, .. }
            | Self::Module { on_click, .. } => on_click.as_ref(),
            Self::Image { .. } => None,
        }
    }

    /// The action the node runs on hover, if any.
    #[must_use]
    pub const fn on_hover(&self) -> Option<&UiAction> {
        match self {
            Self::Text { on_hover, .. }
            | Self::Flex { on_hover, .. }
            | Self::Grid { on_hover, .. }
            | Self::Progress { on_hover, .. }
            | Self::Rect { on_hover, .. }
            | Self::Module { on_hover, .. } => on_hover.as_ref(),
            Self::Image { .. } => None,
        }
    }

    #[must_use]
    pub(crate) fn tooltip(&self) -> Option<&StyledNode> {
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

impl KeyedTree for RenderNode {
    fn children(&self) -> &[Self] {
        Self::children(self)
    }

    fn node_key(&self) -> Option<&NodeKey> {
        Self::node_key(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vdom::domain::SurfaceSpace;
    use cranky_primitives::geometry::Position;

    #[test]
    fn test_render_node_accessors() {
        let rect = Rect::new(Position::new(0, 0), Size::new(10, 10));
        let node = RenderNode::Rect {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect,
            style: ComputedStyle::default(),
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        };
        assert_eq!(node.rect(), rect);
        assert_eq!(node.on_click(), None);
        assert_eq!(node.on_hover(), None);
        assert_eq!(node.popup(), None);
        assert_eq!(node.panel(), None);
    }
}
