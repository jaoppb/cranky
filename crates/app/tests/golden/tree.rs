//! Finding the node of a rendered tree a pointer state is put on.

use cranky_render::vdom::domain::{NodePath, NodeRef, SurfaceSpace, VNode};

/// Whether `node` has every class of `classes`.
pub(crate) fn has_classes(node: &VNode, classes: &[String]) -> bool {
    classes.iter().all(|wanted| {
        node.class_names()
            .is_some_and(|names| names.iter().any(|name| name.as_str() == wanted))
    })
}

/// The first node of `root`, parents before children, that `wanted` accepts, and the ref to it in
/// the tree of `surface`.
pub(crate) fn first<'a>(
    root: &'a VNode,
    surface: SurfaceSpace,
    wanted: &dyn Fn(&VNode) -> bool,
) -> Option<(&'a VNode, NodeRef)> {
    descend(root, NodePath::root_in(surface), wanted)
}

fn descend<'a>(
    node: &'a VNode,
    path: NodePath,
    wanted: &dyn Fn(&VNode) -> bool,
) -> Option<(&'a VNode, NodeRef)> {
    if wanted(node) {
        return Some((node, NodeRef::new(Vec::new(), path)));
    }
    node.children()
        .iter()
        .enumerate()
        .find_map(|(index, child)| descend(child, path.child(index), wanted))
}

/// The content of the first popup a node of `root` opens.
pub(crate) fn popup_content(root: &VNode) -> Option<&VNode> {
    root.popup()
        .map(cranky_render::vdom::domain::PopupSpec::content)
        .or_else(|| root.children().iter().find_map(popup_content))
}
