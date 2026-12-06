//! Specs for the floating content a node can open: popups, panels and the layer-shell options
//! panels carry.
pub mod anchor;
pub mod panel;
mod popup;
#[cfg(test)]
mod tests;

pub(crate) use anchor::{
    ExclusiveZone, HorizontalAnchor, KeyboardInteractivity, PanelAnchor, PanelLayer, VerticalAnchor,
};
pub(crate) use panel::{PanelSpec, PanelSurface};
pub use popup::{AnchorDirection, PopupOffset, PopupSpec};
