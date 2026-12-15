//! `PanelSpec`: a panel's content and its layer-shell placement (layer, anchor, margin, exclusive
//! zone, keyboard interactivity).
use super::anchor::{ExclusiveZone, KeyboardInteractivity, PanelAnchor, PanelLayer};
use crate::vdom::domain::VNode;
use cranky_config::domain::MarginConfig;
use serde::Deserialize;

/// A panel a node opens: its content and how it sits on the screen.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PanelSpec {
    content: Box<VNode>,
    #[serde(default)]
    layer: PanelLayer,
    #[serde(default)]
    anchor: PanelAnchor,
    #[serde(default)]
    margin: MarginConfig,
    #[serde(default)]
    exclusive_zone: ExclusiveZone,
    #[serde(default)]
    keyboard: KeyboardInteractivity,
}

impl PanelSpec {
    /// A panel showing `content` with the default layer, anchor, margin, zone and keyboard mode.
    #[must_use]
    pub fn new(content: Box<VNode>) -> Self {
        Self {
            content,
            layer: PanelLayer::Top,
            anchor: PanelAnchor::none(),
            margin: MarginConfig::default(),
            exclusive_zone: ExclusiveZone::none(),
            keyboard: KeyboardInteractivity::None,
        }
    }

    /// This panel on `layer`.
    #[must_use]
    pub const fn with_layer(mut self, layer: PanelLayer) -> Self {
        self.layer = layer;
        self
    }

    /// This panel anchored to `anchor`.
    #[must_use]
    pub const fn with_anchor(mut self, anchor: PanelAnchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// This panel with `margin`.
    #[must_use]
    pub const fn with_margin(mut self, margin: MarginConfig) -> Self {
        self.margin = margin;
        self
    }

    /// This panel reserving `exclusive_zone`.
    #[must_use]
    pub const fn with_exclusive_zone(mut self, exclusive_zone: ExclusiveZone) -> Self {
        self.exclusive_zone = exclusive_zone;
        self
    }

    /// This panel taking keyboard input as `keyboard` says.
    #[must_use]
    pub const fn with_keyboard(mut self, keyboard: KeyboardInteractivity) -> Self {
        self.keyboard = keyboard;
        self
    }

    /// What the panel shows.
    #[must_use]
    pub fn content(&self) -> &VNode {
        &self.content
    }

    /// The layer the panel lives on.
    #[must_use]
    pub const fn layer(&self) -> PanelLayer {
        self.layer
    }

    /// The edges the panel is anchored to.
    #[must_use]
    pub const fn anchor(&self) -> PanelAnchor {
        self.anchor
    }

    /// The margin around the panel.
    #[must_use]
    pub const fn margin(&self) -> &MarginConfig {
        &self.margin
    }

    /// The space the panel reserves.
    #[must_use]
    pub const fn exclusive_zone(&self) -> ExclusiveZone {
        self.exclusive_zone
    }

    /// How the panel takes keyboard input.
    #[must_use]
    pub const fn keyboard(&self) -> KeyboardInteractivity {
        self.keyboard
    }

    /// The layer-shell placement this spec asks for, without its content.
    #[must_use]
    pub const fn surface(&self) -> PanelSurface {
        PanelSurface {
            layer: self.layer,
            anchor: self.anchor,
            margin: self.margin,
            exclusive_zone: self.exclusive_zone,
            keyboard: self.keyboard,
        }
    }
}

/// Where and how a panel's layer surface sits: its layer, the edges it anchors to, its margin,
/// its exclusive zone and its keyboard mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelSurface {
    layer: PanelLayer,
    anchor: PanelAnchor,
    margin: MarginConfig,
    exclusive_zone: ExclusiveZone,
    keyboard: KeyboardInteractivity,
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl PanelSurface {
        #[must_use]
        pub(crate) const fn layer(&self) -> PanelLayer {
            self.layer
        }

        #[must_use]
        pub(crate) const fn anchor(&self) -> PanelAnchor {
            self.anchor
        }

        #[must_use]
        pub(crate) const fn margin(&self) -> &MarginConfig {
            &self.margin
        }

        #[must_use]
        pub(crate) const fn exclusive_zone(&self) -> ExclusiveZone {
            self.exclusive_zone
        }

        #[must_use]
        pub(crate) const fn keyboard(&self) -> KeyboardInteractivity {
            self.keyboard
        }
    }
}
