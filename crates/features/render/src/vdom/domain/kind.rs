//! `VNodeKind`: what a node is (flex, grid, text, progress, rect, image or embedded module) and the
//! data specific to that kind.
use super::slider::SliderSpec;
use super::tag::TextContent;
use super::vnode::VNode;
use crate::styling::domain::{Orientation, ProgressValue};
use cranky_images::domain::source::ImageSrc;
use cranky_primitives::geometry::Size;
use cranky_primitives::{BinaryData, ModuleInstanceId, ModuleName, ModuleOptions};
use serde::Deserialize;

/// The size of a picture whose pixels are not there yet.
const fn no_pixels() -> Size {
    Size::new(0, 0)
}

/// What a node is: a container, text, a progress bar, a rect, an image or an embedded module.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type")]
pub enum VNodeKind {
    /// A flex container.
    #[serde(rename = "flex")]
    Flex {
        /// The container's children, in order.
        #[serde(default)]
        children: Vec<VNode>,
    },
    /// A grid container.
    #[serde(rename = "grid")]
    Grid {
        /// The container's children, in order.
        #[serde(default)]
        children: Vec<VNode>,
    },
    /// A run of text.
    #[serde(rename = "text")]
    Text {
        /// The text shown; empty when the script gave none.
        #[serde(default)]
        text: TextContent,
    },
    /// A progress bar, or a slider, which is one that takes pointer input.
    #[serde(rename = "progress")]
    Progress {
        /// How full the bar is.
        #[serde(default)]
        value: ProgressValue,
        /// Which way the bar fills.
        #[serde(default)]
        orientation: Orientation,
        /// Set when the bar is a slider: its range and what it calls on a change.
        #[serde(default)]
        slider: Option<SliderSpec>,
    },
    /// A plain rectangle.
    #[serde(rename = "rect")]
    Rect,
    /// A picture.
    #[serde(rename = "image")]
    Image {
        /// The RGBA pixels; empty for a picture named by `src` until the pipeline resolves it.
        #[serde(default)]
        data: BinaryData,
        /// The size of the picture in pixels.
        #[serde(default = "no_pixels")]
        pixel_size: Size,
        /// Where the picture is loaded from, when the script named it instead of giving pixels.
        #[serde(default)]
        src: Option<ImageSrc>,
        /// What is drawn in the picture's place while `src` loads or after it failed.
        #[serde(default)]
        fallback: Option<Box<VNode>>,
    },
    /// A child module embedded with `ui.module`.
    #[serde(rename = "module")]
    Module {
        /// The name of the module.
        name: ModuleName,
        /// Which instance of it, when several are embedded.
        #[serde(default)]
        instance_id: Option<ModuleInstanceId>,
        /// The options the embedding passed.
        #[serde(default)]
        options: ModuleOptions,
    },
}

/// What an embedded module is made from: its name, instance and options.
#[derive(Debug, Clone, PartialEq)]
pub struct ModuleParams {
    name: ModuleName,
    instance_id: Option<ModuleInstanceId>,
    options: ModuleOptions,
}

impl ModuleParams {
    /// Gathers the name, instance and options of an embedded module.
    #[must_use]
    pub const fn new(
        name: ModuleName,
        instance_id: Option<ModuleInstanceId>,
        options: ModuleOptions,
    ) -> Self {
        Self {
            name,
            instance_id,
            options,
        }
    }

    #[must_use]
    pub(crate) fn into_parts(self) -> (ModuleName, Option<ModuleInstanceId>, ModuleOptions) {
        (self.name, self.instance_id, self.options)
    }
}
