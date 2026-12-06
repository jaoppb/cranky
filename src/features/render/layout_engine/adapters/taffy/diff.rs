//! Diffs a new styled tree against the previous layout state and emits the taffy patch that
//! reconciles them, positionally or by key.

use super::reconciler::{ChildrenPatch, LayoutState, Patch, Update};
use super::style::node_to_style;
use crate::features::render::layout_engine::domain::StyledNode;
use crate::features::render::styling::domain::{Orientation, ProgressValue};
use crate::features::render::vdom::domain::{NodeKey, TextContent};
use crate::shared::canvas::ports::text::TextMeasurer;
use crate::shared::primitives::geometry::Size;
use std::collections::{HashMap, HashSet};
use taffy::style::Style;
use taffy::tree::NodeId;

/// What sizes a leaf besides its style: its text, its value and orientation, or its pixel size.
#[derive(PartialEq)]
enum LeafContent<'a> {
    Text(&'a TextContent),
    Progress(&'a ProgressValue, &'a Orientation),
    Rect,
    Image(&'a Size),
}

/// The content of `node`, or `None` for a container or a module.
const fn leaf_content(node: &StyledNode) -> Option<LeafContent<'_>> {
    match node {
        StyledNode::Text { text, .. } => Some(LeafContent::Text(text)),
        StyledNode::Progress {
            value, orientation, ..
        } => Some(LeafContent::Progress(value, orientation)),
        StyledNode::Rect { .. } => Some(LeafContent::Rect),
        StyledNode::Image { pixel_size, .. } => Some(LeafContent::Image(pixel_size)),
        StyledNode::Flex { .. } | StyledNode::Grid { .. } | StyledNode::Module { .. } => None,
    }
}

/// Diffs two leaves of the same kind: kept when nothing that sizes or styles
/// them changed, updated in place with a fresh style otherwise. `None` for a
/// container or a module, and for two leaves of different kinds, which `diff`
/// has already replaced before asking.
fn diff_leaf<'a>(
    old_state: &'a LayoutState,
    new_layout: &'a StyledNode,
    measurer: &mut dyn TextMeasurer,
) -> Option<Patch<'a>> {
    let (Some(old_content), Some(new_content)) =
        (leaf_content(&old_state.layout), leaf_content(new_layout))
    else {
        return None;
    };
    if std::mem::discriminant(&old_content) != std::mem::discriminant(&new_content) {
        return None;
    }
    if old_content == new_content && old_state.layout.style() == new_layout.style() {
        return Some(Patch::Keep(old_state));
    }
    Some(restyle(old_state, new_layout, measurer))
}

/// Updates `old_state`'s node in place with `new_layout`'s fresh style, leaving its children
/// alone.
fn restyle<'a>(
    old_state: &'a LayoutState,
    new_layout: &'a StyledNode,
    measurer: &mut dyn TextMeasurer,
) -> Patch<'a> {
    let style = node_to_style(new_layout, measurer);
    Patch::Update(Update {
        old_state,
        new_layout,
        style: Box::new(Some(style)),
        children: None,
    })
}

#[must_use]
pub(super) fn diff<'a>(
    old_state: &'a LayoutState,
    new_layout: &'a StyledNode,
    measurer: &mut dyn TextMeasurer,
) -> Patch<'a> {
    if std::mem::discriminant(&old_state.layout) != std::mem::discriminant(new_layout) {
        return Patch::Replace {
            old_state,
            new_layout,
        };
    }

    if let Some(patch) = diff_leaf(old_state, new_layout, measurer) {
        return patch;
    }

    match (&old_state.layout, new_layout) {
        (StyledNode::Flex { .. }, StyledNode::Flex { .. })
        | (StyledNode::Grid { .. }, StyledNode::Grid { .. }) => {
            diff_container(old_state, new_layout, measurer)
        }
        (StyledNode::Module { .. }, StyledNode::Module { .. }) => {
            restyle(old_state, new_layout, measurer)
        }
        _ => Patch::Replace {
            old_state,
            new_layout,
        },
    }
}

/// Whether every key in `keys` is present and unique. Vacuously true for an
/// empty iterator, so callers must also check that at least one child was
/// actually keyed before trusting this as "this list may use keyed
/// reconciliation".
fn fully_keyed<'a>(keys: impl Iterator<Item = Option<&'a str>>) -> bool {
    let mut seen = HashSet::new();
    for key in keys {
        match key {
            Some(name) if seen.insert(name) => {}
            _ => return false,
        }
    }
    true
}

/// Matches `new_children` to `old_children` strictly by index — the
/// long-standing behavior, kept for containers that don't use `key`.
fn diff_children_positional<'a>(
    old_children: &'a [LayoutState],
    new_children: &'a [StyledNode],
    measurer: &mut dyn TextMeasurer,
) -> ChildrenPatch<'a> {
    let mut patches = Vec::with_capacity(new_children.len());
    for (index, new_child) in new_children.iter().enumerate() {
        if let Some(old_child) = old_children.get(index) {
            patches.push(diff(old_child, new_child, measurer));
        } else {
            patches.push(Patch::Create {
                new_layout: new_child,
            });
        }
    }

    let removed = old_children
        .iter()
        .skip(new_children.len())
        .map(|old_child| old_child.root_node)
        .collect();

    ChildrenPatch { patches, removed }
}

/// Matches `new_children` to `old_children` by `NodeKey`, so a container can
/// reorder, insert, or remove a middle child without every sibling after it
/// being torn down and rebuilt (the positional path's failure mode).
///
/// Requires every child on both sides to carry a unique key — enforced by
/// the caller via `fully_keyed` before this is ever reached.
fn diff_children_keyed<'a>(
    old_children: &'a [LayoutState],
    new_children: &'a [StyledNode],
    measurer: &mut dyn TextMeasurer,
) -> ChildrenPatch<'a> {
    let old_by_key = index_by_key(old_children);
    let mut matched_keys: HashSet<&str> = HashSet::with_capacity(new_children.len());
    let mut patches = Vec::with_capacity(new_children.len());
    for new_child in new_children {
        // `fully_keyed` gated entry into this function, so every new child
        // has a key.
        let Some(key) = new_child.node_key().map(NodeKey::as_str) else {
            patches.push(Patch::Create {
                new_layout: new_child,
            });
            continue;
        };
        if let Some(&old_child) = old_by_key.get(key) {
            matched_keys.insert(key);
            patches.push(diff(old_child, new_child, measurer));
        } else {
            patches.push(Patch::Create {
                new_layout: new_child,
            });
        }
    }
    let removed = unmatched_nodes(old_children, &matched_keys);
    ChildrenPatch { patches, removed }
}

/// The keyed children of `old_children`, by key.
fn index_by_key(old_children: &[LayoutState]) -> HashMap<&str, &LayoutState> {
    let mut old_by_key = HashMap::with_capacity(old_children.len());
    for old_child in old_children {
        if let Some(key) = old_child.layout.node_key() {
            old_by_key.insert(key.as_str(), old_child);
        }
    }
    old_by_key
}

/// The nodes of the `old_children` whose key no new child matched, or that had no key.
fn unmatched_nodes(old_children: &[LayoutState], matched_keys: &HashSet<&str>) -> Vec<NodeId> {
    old_children
        .iter()
        .filter(|old_child| {
            old_child
                .layout
                .node_key()
                .is_none_or(|key| !matched_keys.contains(key.as_str()))
        })
        .map(|old_child| old_child.root_node)
        .collect()
}

pub(super) fn diff_container<'a>(
    old_state: &'a LayoutState,
    new_layout: &'a StyledNode,
    measurer: &mut dyn TextMeasurer,
) -> Patch<'a> {
    let new_children = new_layout.children();
    let style = changed_style(old_state, new_layout, measurer);
    let old_children = old_state.children.as_slice();
    let keyed = reconciles_by_key(old_children, new_layout);
    let children = if keyed {
        diff_children_keyed(old_children, new_children, measurer)
    } else {
        diff_children_positional(old_children, new_children, measurer)
    };

    Patch::Update(Update {
        old_state,
        new_layout,
        style: Box::new(style),
        children: Some(children),
    })
}

/// The new taffy style of `new_layout`, or `None` when its computed style did not change.
fn changed_style(
    old_state: &LayoutState,
    new_layout: &StyledNode,
    measurer: &mut dyn TextMeasurer,
) -> Option<Style> {
    if old_state.layout.style() == new_layout.style() {
        None
    } else {
        Some(node_to_style(new_layout, measurer))
    }
}

/// Whether `new_layout`'s children are matched to `old_children` by key: when some child on
/// either side is keyed and every child on both sides has a unique key. Some keys but not that
/// is logged, and falls back to matching by position.
fn reconciles_by_key(old_children: &[LayoutState], new_layout: &StyledNode) -> bool {
    let new_children = new_layout.children();
    let old_keys = || {
        old_children
            .iter()
            .map(|old_child| old_child.layout.node_key().map(NodeKey::as_str))
    };
    let new_keys = || {
        new_children
            .iter()
            .map(|new_child| new_child.node_key().map(NodeKey::as_str))
    };
    let any_keyed = old_keys().any(|key| key.is_some()) || new_keys().any(|key| key.is_some());
    let keyed = any_keyed && fully_keyed(old_keys()) && fully_keyed(new_keys());
    if any_keyed && !keyed {
        log_mixed_keys(new_layout);
    }
    keyed
}

/// Logs that `new_layout`'s children mix keyed and unkeyed ones, or repeat a key.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_mixed_keys(new_layout: &StyledNode) {
    tracing::warn!(
        path = ?new_layout.path(),
        "container has a mix of keyed and unkeyed children, or a duplicate key; \
         falling back to positional layout reconciliation for this render"
    );
}

#[cfg(test)]
mod tests {
    use super::diff;
    use crate::features::render::layout_engine::adapters::taffy::reconciler::{
        LayoutState, Patch, Update,
    };
    use crate::features::render::layout_engine::domain::{NodePath, StyledNode, SurfaceSpace};
    use crate::features::render::styling::domain::{
        ComputedStyle, CssLength, Orientation, ProgressValue,
    };
    use crate::features::render::vdom::domain::TextContent;
    use crate::shared::canvas::ports::text::TextFont;
    use crate::shared::canvas::ports::text::TextMeasurer;
    use crate::shared::primitives::BinaryData;
    use crate::shared::primitives::geometry::Size;
    use taffy::tree::NodeId;

    struct FixedMeasurer;

    impl TextMeasurer for FixedMeasurer {
        fn measure(&mut self, _text: &str, _font: TextFont<'_>) -> Size {
            Size::new(10, 10)
        }
    }

    fn state(layout: StyledNode) -> LayoutState {
        LayoutState {
            root_node: NodeId::from(7_u64),
            layout,
            children: Vec::new(),
        }
    }

    fn wide() -> ComputedStyle {
        let mut style = ComputedStyle::default();
        style.set_width(CssLength::Pixels(40.0));
        style
    }

    fn text(content: &str, style: ComputedStyle) -> StyledNode {
        StyledNode::Text {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            text: TextContent::new(content.to_string()),
            style,
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    fn progress(value: f32, orientation: Orientation, style: ComputedStyle) -> StyledNode {
        StyledNode::Progress {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            value: ProgressValue::new(value).unwrap(),
            orientation,
            style,
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    fn rect(style: ComputedStyle) -> StyledNode {
        StyledNode::Rect {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            style,
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    fn image(pixel_size: Size, style: ComputedStyle) -> StyledNode {
        StyledNode::Image {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            data: BinaryData::new(vec![0_u8; 4]),
            pixel_size,
            style,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    /// `Some(true)` when the leaf is kept, `Some(false)` when it is updated in
    /// place with a fresh style and no child list, `None` for any other patch.
    fn kept(old: &StyledNode, new: &StyledNode) -> Option<bool> {
        let old_state = state(old.clone());
        match diff(&old_state, new, &mut FixedMeasurer) {
            Patch::Keep(kept_state) => {
                assert!(std::ptr::eq(kept_state, &raw const old_state));
                Some(true)
            }
            Patch::Update(Update {
                old_state: updated,
                new_layout,
                style,
                children,
            }) => {
                assert!(std::ptr::eq(updated, &raw const old_state));
                assert_eq!(new_layout, new);
                assert!(style.is_some());
                assert!(children.is_none());
                Some(false)
            }
            Patch::Replace { .. } | Patch::Create { .. } => None,
        }
    }

    #[test]
    fn identical_leaves_are_kept() {
        let leaves = [
            text("a", ComputedStyle::default()),
            progress(0.5, Orientation::Horizontal, ComputedStyle::default()),
            rect(ComputedStyle::default()),
            image(Size::new(2, 2), ComputedStyle::default()),
        ];
        for leaf in &leaves {
            assert_eq!(kept(leaf, leaf), Some(true), "{leaf:?}");
        }
    }

    #[test]
    fn a_text_leaf_is_updated_when_its_text_or_style_changes() {
        let old = text("a", ComputedStyle::default());
        assert_eq!(
            kept(&old, &text("b", ComputedStyle::default())),
            Some(false)
        );
        assert_eq!(kept(&old, &text("a", wide())), Some(false));
    }

    #[test]
    fn a_progress_leaf_is_updated_when_its_value_orientation_or_style_changes() {
        let old = progress(0.5, Orientation::Horizontal, ComputedStyle::default());
        let changed = [
            progress(0.75, Orientation::Horizontal, ComputedStyle::default()),
            progress(0.5, Orientation::Vertical, ComputedStyle::default()),
            progress(0.5, Orientation::Horizontal, wide()),
        ];
        for new in &changed {
            assert_eq!(kept(&old, new), Some(false), "{new:?}");
        }
    }

    #[test]
    fn a_rect_leaf_is_updated_when_its_style_changes() {
        assert_eq!(
            kept(&rect(ComputedStyle::default()), &rect(wide())),
            Some(false)
        );
    }

    #[test]
    fn an_image_leaf_is_updated_when_its_pixel_size_or_style_changes() {
        let old = image(Size::new(2, 2), ComputedStyle::default());
        assert_eq!(
            kept(&old, &image(Size::new(4, 2), ComputedStyle::default())),
            Some(false)
        );
        assert_eq!(kept(&old, &image(Size::new(2, 2), wide())), Some(false));
    }

    #[test]
    fn a_leaf_of_another_kind_is_replaced() {
        assert_eq!(
            kept(
                &rect(ComputedStyle::default()),
                &text("a", ComputedStyle::default())
            ),
            None
        );
    }
}
