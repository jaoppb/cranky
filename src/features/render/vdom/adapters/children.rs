//! Child-list diffing: keyed when every sibling on both sides carries a unique key, positional
//! otherwise.
use crate::features::render::vdom::domain::{ChildPatchOp, NodeId, Patch, VNode};
use std::collections::{HashMap, HashSet};

/// Whether every child in `children` carries a key, with no duplicates.
/// Vacuously true for an empty slice — callers must separately check that at
/// least one child is keyed before treating that as "safe to key this list".
fn fully_keyed(children: &[VNode]) -> bool {
    let mut seen = HashSet::new();
    children
        .iter()
        .all(|child| child.key().is_some_and(|key| seen.insert(key.as_str())))
}

/// The two child lists of one parent being reconciled: the children it had and the ones it has
/// now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ChildLists<'a> {
    old: &'a [VNode],
    new: &'a [VNode],
}

impl<'a> ChildLists<'a> {
    #[must_use]
    pub(crate) const fn new(old: &'a [VNode], new: &'a [VNode]) -> Self {
        Self { old, new }
    }
}

#[must_use]
pub(crate) fn diff_children_with<F>(
    parent_id: NodeId,
    lists: ChildLists<'_>,
    diff_nodes_fn: F,
) -> Patch
where
    F: Fn(&VNode, &VNode) -> Patch,
{
    // Keyed reconciliation requires *every* sibling on both sides to carry a
    // unique key: a mix of keyed and unkeyed children, or a duplicate key,
    // has no well-defined match and silently produced wrong Move/Remove
    // pairs before — falling back to positional (with a warning) is honest
    // about not knowing which child is which.
    let any_keyed = lists.old.iter().any(|child| child.key().is_some())
        || lists.new.iter().any(|child| child.key().is_some());
    let keyed = any_keyed && fully_keyed(lists.old) && fully_keyed(lists.new);

    if any_keyed && !keyed {
        log_positional_fallback(parent_id);
    }

    let child_patches = if keyed {
        keyed_patches(lists, &diff_nodes_fn)
    } else {
        positional_patches(lists, &diff_nodes_fn)
    };
    children_patch(parent_id, child_patches)
}

/// Warns that a child list with a mix of keyed and unkeyed children, or a duplicate key, is
/// reconciled by position this render.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_positional_fallback(parent_id: NodeId) {
    tracing::warn!(
        parent_id = %parent_id,
        "child list has a mix of keyed and unkeyed children, or a duplicate key; \
         falling back to positional reconciliation for this render"
    );
}

/// Matches the children by position: shared positions are updated, the longer list's tail
/// inserted or removed.
fn positional_patches<F>(lists: ChildLists<'_>, diff_nodes_fn: &F) -> Vec<ChildPatchOp>
where
    F: Fn(&VNode, &VNode) -> Patch,
{
    let mut child_patches = Vec::new();
    let max_len = std::cmp::max(lists.old.len(), lists.new.len());
    for index in 0..max_len {
        match (lists.old.get(index), lists.new.get(index)) {
            (Some(old_child), Some(new_child)) => {
                let patch = diff_nodes_fn(old_child, new_child);
                push_update(&mut child_patches, old_child, patch);
            }
            (None, Some(new_child)) => child_patches.push(insert_op(index, new_child)),
            (Some(old_child), None) => child_patches.push(remove_op(old_child, index)),
            (None, None) => {}
        }
    }
    child_patches
}

/// Pushes an `Update` of `old_child` with `patch`, unless the patch is `NoChange`.
fn push_update(child_patches: &mut Vec<ChildPatchOp>, old_child: &VNode, patch: Patch) {
    if !patch.is_no_change() {
        child_patches.push(ChildPatchOp::Update {
            node_id: old_child.node_id(),
            patch: Box::new(patch),
        });
    }
}

/// Inserts a copy of `new_child` at `index`.
fn insert_op(index: usize, new_child: &VNode) -> ChildPatchOp {
    ChildPatchOp::Insert {
        index,
        node: Box::new(new_child.clone()),
    }
}

/// Removes `old_child` from `index`.
const fn remove_op(old_child: &VNode, index: usize) -> ChildPatchOp {
    ChildPatchOp::Remove {
        node_id: old_child.node_id(),
        index,
    }
}

/// `NoChange` when no child changed, else the parent's `UpdateChildren`, traced with its count.
fn children_patch(parent_id: NodeId, child_patches: Vec<ChildPatchOp>) -> Patch {
    if child_patches.is_empty() {
        Patch::NoChange
    } else {
        log_child_patches(parent_id, child_patches.len());
        Patch::UpdateChildren {
            node_id: parent_id,
            child_patches,
        }
    }
}

/// Traces how many child patches the reconciliation of `parent_id`'s children produced.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_child_patches(parent_id: NodeId, patch_count: usize) {
    tracing::trace!(
        parent_id = %parent_id,
        patch_count,
        "Child reconciliation produced patches"
    );
}

/// Each old child of a fully keyed list by its key, with its index.
fn index_by_key(children: &[VNode]) -> HashMap<&str, (usize, &VNode)> {
    let mut old_map = HashMap::new();
    for (idx, child) in children.iter().enumerate() {
        if let Some(key) = child.key() {
            old_map.insert(key.as_str(), (idx, child));
        }
    }
    old_map
}

/// A new child matched by key to an old one, with the index each sits at.
struct KeyedMatch<'a> {
    source: usize,
    target: usize,
    old_child: &'a VNode,
    new_child: &'a VNode,
}

/// Matches the new children to the old ones by key, in new-list order: a moved match is moved
/// then updated, an unmatched new child inserted; old children left unmatched are removed last,
/// in old-list order.
fn keyed_patches<F>(lists: ChildLists<'_>, diff_nodes_fn: &F) -> Vec<ChildPatchOp>
where
    F: Fn(&VNode, &VNode) -> Patch,
{
    let old_map = index_by_key(lists.old);
    let mut matched_old_indices = HashSet::new();
    let mut child_patches = Vec::new();
    for (new_idx, new_child) in lists.new.iter().enumerate() {
        match new_child.key().and_then(|key| old_map.get(key.as_str())) {
            Some(&(old_idx, old_child)) => {
                matched_old_indices.insert(old_idx);
                let matched = KeyedMatch {
                    source: old_idx,
                    target: new_idx,
                    old_child,
                    new_child,
                };
                push_keyed_match(&mut child_patches, &matched, diff_nodes_fn);
            }
            None => child_patches.push(insert_op(new_idx, new_child)),
        }
    }
    push_unmatched_removals(&mut child_patches, lists.old, &matched_old_indices);
    child_patches
}

/// Pushes a `Move` when the match changed position, then its `Update` when its content changed.
fn push_keyed_match<F>(
    child_patches: &mut Vec<ChildPatchOp>,
    matched: &KeyedMatch<'_>,
    diff_nodes_fn: &F,
) where
    F: Fn(&VNode, &VNode) -> Patch,
{
    if matched.source != matched.target {
        child_patches.push(ChildPatchOp::Move {
            node_id: matched.old_child.node_id(),
            source: matched.source,
            target: matched.target,
        });
    }
    let patch = diff_nodes_fn(matched.old_child, matched.new_child);
    push_update(child_patches, matched.old_child, patch);
}

/// Pushes a `Remove` for every old child no new child matched, in old-list order.
fn push_unmatched_removals(
    child_patches: &mut Vec<ChildPatchOp>,
    old: &[VNode],
    matched_old_indices: &HashSet<usize>,
) {
    for (idx, child) in old.iter().enumerate() {
        if !matched_old_indices.contains(&idx) {
            child_patches.push(remove_op(child, idx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::render::vdom::domain::{
        ElementSelectors, Interactions, NodeKey, TextContent,
    };

    fn text(content: &str) -> VNode {
        VNode::new_text(
            TextContent::new(content.to_string()),
            ElementSelectors::default(),
            Interactions::default(),
        )
    }

    fn keyed(key: &str, content: &str) -> VNode {
        text(content).with_key(NodeKey::new(key).unwrap())
    }

    /// Stands in for the node differ: equal nodes are unchanged, anything
    /// else is replaced.
    fn replace_if_different(old: &VNode, new: &VNode) -> Patch {
        if old == new {
            Patch::NoChange
        } else {
            Patch::Replace {
                old_node_id: old.node_id(),
                new_node: Box::new(new.clone()),
            }
        }
    }

    /// The `Move` of `node` from index `source` to index `target`.
    fn move_op(node: &VNode, source: usize, target: usize) -> ChildPatchOp {
        ChildPatchOp::Move {
            node_id: node.node_id(),
            source,
            target,
        }
    }

    fn child_patches(old: &[VNode], new: &[VNode]) -> Vec<ChildPatchOp> {
        let parent = text("parent").node_id();
        match diff_children_with(parent, ChildLists::new(old, new), replace_if_different) {
            Patch::UpdateChildren {
                node_id,
                child_patches,
            } => {
                assert_eq!(node_id, parent);
                child_patches
            }
            Patch::NoChange => Vec::new(),
            other => panic!("unexpected patch: {other:?}"),
        }
    }

    #[test]
    fn identical_lists_produce_no_change() {
        let children = [keyed("a", "1"), keyed("b", "2")];
        let parent = text("parent").node_id();
        assert_eq!(
            diff_children_with(
                parent,
                ChildLists::new(&children, &children),
                replace_if_different
            ),
            Patch::NoChange
        );
    }

    #[test]
    fn keyed_lists_move_matches_insert_new_keys_and_remove_missing_ones() {
        let (first, second, third) = (keyed("a", "1"), keyed("b", "2"), keyed("c", "3"));
        let fourth = keyed("d", "4");
        let old = [first.clone(), second.clone(), third.clone()];
        let new = [third.clone(), first.clone(), fourth.clone()];

        assert_eq!(
            child_patches(&old, &new),
            vec![
                move_op(&third, 2, 0),
                move_op(&first, 0, 1),
                ChildPatchOp::Insert {
                    index: 2,
                    node: Box::new(fourth),
                },
                ChildPatchOp::Remove {
                    node_id: second.node_id(),
                    index: 1,
                },
            ]
        );
    }

    #[test]
    fn keyed_children_left_unmatched_are_removed_last_in_old_list_order() {
        let (first, second, third) = (keyed("a", "1"), keyed("b", "2"), keyed("c", "3"));
        let old = [first.clone(), second.clone(), third.clone()];

        assert_eq!(
            child_patches(&old, std::slice::from_ref(&second)),
            vec![
                move_op(&second, 1, 0),
                ChildPatchOp::Remove {
                    node_id: first.node_id(),
                    index: 0,
                },
                ChildPatchOp::Remove {
                    node_id: third.node_id(),
                    index: 2,
                },
            ]
        );
    }

    #[test]
    fn keyed_match_in_place_is_updated_against_its_old_node_without_a_move() {
        let old = [keyed("a", "1"), keyed("b", "2")];
        let changed = keyed("b", "two");
        let new = [old[0].clone(), changed.clone()];

        assert_eq!(
            child_patches(&old, &new),
            vec![ChildPatchOp::Update {
                node_id: old[1].node_id(),
                patch: Box::new(Patch::Replace {
                    old_node_id: old[1].node_id(),
                    new_node: Box::new(changed),
                }),
            }]
        );
    }

    #[test]
    fn unkeyed_lists_are_matched_by_position_and_the_tail_is_removed() {
        let old = [text("1"), text("2"), text("3")];
        let changed = text("one");
        let new = [changed.clone()];

        assert_eq!(
            child_patches(&old, &new),
            vec![
                ChildPatchOp::Update {
                    node_id: old[0].node_id(),
                    patch: Box::new(Patch::Replace {
                        old_node_id: old[0].node_id(),
                        new_node: Box::new(changed),
                    }),
                },
                ChildPatchOp::Remove {
                    node_id: old[1].node_id(),
                    index: 1,
                },
                ChildPatchOp::Remove {
                    node_id: old[2].node_id(),
                    index: 2,
                },
            ]
        );
    }

    #[test]
    fn unkeyed_lists_insert_the_extra_tail() {
        let old = [text("1")];
        let added = text("2");
        let new = [old[0].clone(), added.clone()];

        assert_eq!(
            child_patches(&old, &new),
            vec![ChildPatchOp::Insert {
                index: 1,
                node: Box::new(added),
            }]
        );
    }
}
