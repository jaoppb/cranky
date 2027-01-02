//! The items of a column that clips or scrolls keep their natural height.

use super::reconciler::LayoutState;
use crate::layout_engine::domain::{FlexDirection, LayoutError, StyledNode};
use crate::styling::domain::values::FlexShrink;
use taffy::TaffyTree;

/// Stops the children of a column with `overflow-y` from shrinking into it, and lets them shrink
/// again once it has none. A declared `flex-shrink` stands.
pub(super) fn keep_natural_rows(
    taffy: &mut TaffyTree,
    state: &LayoutState,
) -> Result<(), LayoutError> {
    let unset = if is_clipping_column(&state.layout) {
        0.0
    } else {
        1.0
    };
    for child in &state.children {
        let declared = child.layout.style().flex_shrink();
        set_shrink(taffy, child, declared.map_or(unset, FlexShrink::value))?;
        keep_natural_rows(taffy, child)?;
    }
    Ok(())
}

fn is_clipping_column(node: &StyledNode) -> bool {
    let style = node.style();
    matches!(node, StyledNode::Flex { .. })
        && style.overflow_y().is_some()
        && style.flex_direction().unwrap_or_default() == FlexDirection::Column
}

/// Writes `shrink` to the taffy node of `state`, only when it differs, so an unchanged tree
/// stays clean.
fn set_shrink(taffy: &mut TaffyTree, state: &LayoutState, shrink: f32) -> Result<(), LayoutError> {
    let engine_error = |error: taffy::TaffyError| LayoutError::EngineError(error.to_string());
    let mut style = taffy.style(state.root_node).map_err(engine_error)?.clone();
    if (style.flex_shrink - shrink).abs() > f32::EPSILON {
        style.flex_shrink = shrink;
        taffy
            .set_style(state.root_node, style)
            .map_err(engine_error)?;
    }
    Ok(())
}
