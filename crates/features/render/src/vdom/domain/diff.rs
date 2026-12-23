//! The patch a tree diff produces, and the `DiffResult` the render pipeline checks for changes.
use super::identifier::NodeId;
use super::tag::TextContent;
use super::vnode::VNode;
use crate::styling::domain::{Orientation, ProgressValue};
use cranky_images::domain::source::ImageSrc;
use cranky_primitives::geometry::Size;
use cranky_primitives::{BinaryData, ModuleInstanceId, ModuleName, ModuleOptions};

/// What changed between two trees, for one node and below.
#[derive(Debug, Clone, PartialEq)]
pub enum Patch {
    /// Nothing changed.
    NoChange,
    /// The node was replaced by another kind of node.
    Replace {
        /// The node that goes away.
        old_node_id: NodeId,
        /// The node that takes its place.
        new_node: Box<VNode>,
    },
    /// The node's own properties changed.
    UpdateProps {
        /// The node that changed.
        node_id: NodeId,
        /// Whether its classes changed.
        class_changed: bool,
        /// Whether its element id changed.
        id_changed: bool,
        /// Whether its click or hover handlers changed.
        handlers_changed: bool,
        /// The change to its tooltip, if any.
        tooltip_patch: Option<Box<Self>>,
        /// The change to its popup, if any.
        popup_patch: Option<Box<Self>>,
        /// The change to its panel, if any.
        panel_patch: Option<Box<Self>>,
        /// The change to what kind of node it is.
        kind_patch: Box<Self>,
    },
    /// A text node's text changed.
    UpdateText {
        /// The node that changed.
        node_id: NodeId,
        /// The text it has now.
        new_text: TextContent,
    },
    /// A progress bar changed.
    UpdateProgress {
        /// The node that changed.
        node_id: NodeId,
        /// The value it has now.
        new_value: ProgressValue,
        /// The orientation it has now.
        new_orientation: Orientation,
    },
    /// An image's pixels, source or fallback changed.
    UpdateImage {
        /// The node that changed.
        node_id: NodeId,
        /// The pixels it has now.
        new_data: BinaryData,
        /// The size it has now in pixels.
        new_pixel_size: Size,
        /// The source it loads from now, when it names one.
        new_src: Option<ImageSrc>,
    },
    /// An embedded module's name, instance or options changed.
    UpdateModule {
        /// The node that changed.
        node_id: NodeId,
        /// The module it embeds now.
        new_name: ModuleName,
        /// The instance of it it embeds now.
        new_instance_id: Option<ModuleInstanceId>,
        /// The options it passes now.
        new_options: ModuleOptions,
    },
    /// A container's children changed.
    UpdateChildren {
        /// The container.
        node_id: NodeId,
        /// What to do to the children, in order.
        child_patches: Vec<ChildPatchOp>,
    },
}

impl Patch {
    #[must_use]
    pub(crate) const fn is_no_change(&self) -> bool {
        matches!(self, Self::NoChange)
    }
}

/// One step in turning a container's old children into its new ones.
#[derive(Debug, Clone, PartialEq)]
pub enum ChildPatchOp {
    /// A new child goes in.
    Insert {
        /// Where it goes.
        index: usize,
        /// The new child.
        node: Box<VNode>,
    },
    /// A child goes away.
    Remove {
        /// The child that goes.
        node_id: NodeId,
        /// Where it was.
        index: usize,
    },
    /// A child moves.
    Move {
        /// The child that moves.
        node_id: NodeId,
        /// Where it was.
        source: usize,
        /// Where it goes.
        target: usize,
    },
    /// A child stays and changes in place.
    Update {
        /// The child that changes.
        node_id: NodeId,
        /// What changes in it.
        patch: Box<Patch>,
    },
}

/// The outcome of diffing a module's previous tree against its new one; an unchanged result is
/// one of the conditions for the render pipeline to skip styling, layout and painting.
#[derive(Debug, Clone, PartialEq)]
pub struct DiffResult {
    patch: Patch,
}

impl DiffResult {
    /// Wraps `patch` as the result of a diff.
    #[must_use]
    pub const fn new(patch: Patch) -> Self {
        Self { patch }
    }

    /// The result of diffing two identical trees.
    #[must_use]
    pub const fn unchanged() -> Self {
        Self {
            patch: Patch::NoChange,
        }
    }

    /// Whether applying the result changes nothing.
    #[must_use]
    pub const fn is_unchanged(&self) -> bool {
        self.patch.is_no_change()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_diff_result() {
        let res = DiffResult::unchanged();
        assert!(res.is_unchanged());
        assert_eq!(res.patch(), &Patch::NoChange);
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl DiffResult {
        #[must_use]
        pub(crate) const fn patch(&self) -> &Patch {
            &self.patch
        }
    }
}
