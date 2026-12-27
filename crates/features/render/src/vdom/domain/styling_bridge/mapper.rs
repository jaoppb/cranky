//! Maps a resolved `VNode` into the layout engine's `StyledNode`, and works out which of `:hover`,
//! `:active` and `:focus` apply to the node at a given path.
use super::anchor::ResolvedInteraction;
use crate::layout_engine::domain::{StyledNode, StyledPanel, StyledPopup, StyledSlider};
use crate::styling::domain::{ComputedStyle, Orientation, ProgressValue, PseudoClass};
use crate::vdom::domain::{
    ClickHandlers, NodeKey, NodePath, SliderSpec, SurfaceSpace, TextContent, UiAction, VNode,
    VNodeKind,
};
use cranky_primitives::geometry::Size;
use cranky_primitives::{
    BarVariant, BinaryData, Edge, ModuleKey, ModuleOptions, Orientation as BarOrientation,
};

/// What the styling pass resolved for one node, beside what the node itself carries: its computed
/// style, its styled tooltip, popup and panel, and its styled children.
pub(super) struct StyledParts<'a> {
    pub(super) bar: &'a BarVariant,
    pub(super) style: ComputedStyle,
    pub(super) floating: StyledFloating,
    pub(super) children: Vec<StyledNode>,
    /// What a slider's styling pass resolved, for a node that is one.
    pub(super) slider: Option<SliderLook>,
}

/// What the styling pass resolved for a slider beside its own style: the style of its fill and of
/// its handle, and how far along its range the pointer drags it, which it shows instead of its
/// own value.
pub(super) struct SliderLook {
    pub(super) fill: ComputedStyle,
    pub(super) handle: ComputedStyle,
    pub(super) dragged_fraction: Option<f32>,
}

/// A node's styled tooltip, popup and panel, each resolved on its own surface.
pub(super) struct StyledFloating {
    pub(super) tooltip: Option<Box<StyledNode>>,
    pub(super) popup: Option<StyledPopup>,
    pub(super) panel: Option<StyledPanel>,
}

/// What every styled variant carries besides its kind's own data: the node's path, key, style,
/// actions and styled floating parts. Image takes all but the actions.
struct NodeShell {
    path: NodePath,
    node_key: Option<NodeKey>,
    style: ComputedStyle,
    on_click: Option<ClickHandlers>,
    on_hover: Option<UiAction>,
    tooltip: Option<Box<StyledNode>>,
    popup: Option<StyledPopup>,
    panel: Option<StyledPanel>,
    slider: Option<SliderLook>,
}

/// Builds the styled node for `vnode` at `path` from what the styling pass resolved for it, as the
/// `StyledNode` variant of its kind.
#[must_use]
pub(super) fn map_to_styled_node(
    vnode: &VNode,
    path: &NodePath,
    parts: StyledParts<'_>,
) -> StyledNode {
    let bar = parts.bar;
    let (shell, children) = NodeShell::split(vnode, path, parts);
    match vnode.kind() {
        VNodeKind::Flex { .. } => shell.into_flex(children),
        VNodeKind::Grid { .. } => shell.into_grid(children),
        VNodeKind::Text { text } => shell.into_text(text.clone()),
        VNodeKind::Progress {
            value,
            orientation,
            slider,
        } => shell.into_progress((*value, *orientation), slider.as_ref()),
        VNodeKind::Rect => shell.into_rect(),
        VNodeKind::Image {
            data, pixel_size, ..
        } => shell.into_image(data.clone(), *pixel_size),
        VNodeKind::Module {
            name,
            instance_id,
            options,
        } => shell.into_module(bar.key(name.clone(), instance_id.clone()), options.clone()),
    }
}

impl NodeShell {
    /// Splits `parts` into the shell of `vnode` at `path` and its styled children.
    fn split(vnode: &VNode, path: &NodePath, parts: StyledParts<'_>) -> (Self, Vec<StyledNode>) {
        let StyledParts {
            bar: _,
            style,
            floating:
                StyledFloating {
                    tooltip,
                    popup,
                    panel,
                },
            children,
            slider,
        } = parts;
        let shell = Self {
            path: path.clone(),
            node_key: vnode.key().cloned(),
            style,
            on_click: with_scroll(vnode.on_click(), vnode.on_scroll()),
            on_hover: vnode.on_hover().cloned(),
            tooltip,
            popup,
            panel,
            slider,
        };
        (shell, children)
    }

    fn into_flex(self, children: Vec<StyledNode>) -> StyledNode {
        StyledNode::Flex {
            path: self.path,
            node_key: self.node_key,
            children,
            style: self.style,
            on_click: self.on_click,
            on_hover: self.on_hover,
            tooltip: self.tooltip,
            popup: self.popup,
            panel: self.panel,
        }
    }

    fn into_grid(self, children: Vec<StyledNode>) -> StyledNode {
        StyledNode::Grid {
            path: self.path,
            node_key: self.node_key,
            children,
            style: self.style,
            on_click: self.on_click,
            on_hover: self.on_hover,
            tooltip: self.tooltip,
            popup: self.popup,
            panel: self.panel,
        }
    }

    fn into_text(self, text: TextContent) -> StyledNode {
        StyledNode::Text {
            path: self.path,
            node_key: self.node_key,
            text,
            style: self.style,
            on_click: self.on_click,
            on_hover: self.on_hover,
            tooltip: self.tooltip,
            popup: self.popup,
            panel: self.panel,
        }
    }

    fn into_progress(
        self,
        bar: (ProgressValue, Orientation),
        spec: Option<&SliderSpec>,
    ) -> StyledNode {
        let (value, orientation) = bar;
        let (slider, dragged) = match spec.zip(self.slider) {
            Some((spec, look)) => {
                let dragged = look.dragged_fraction;
                let styled = StyledSlider::new(spec.clone(), look.fill, look.handle);
                (Some(Box::new(styled)), dragged)
            }
            None => (None, None),
        };
        let value = dragged
            .and_then(|fraction| ProgressValue::new(fraction.clamp(0.0, 1.0)).ok())
            .unwrap_or(value);
        StyledNode::Progress {
            path: self.path,
            node_key: self.node_key,
            value,
            orientation,
            slider,
            style: self.style,
            on_click: self.on_click,
            on_hover: self.on_hover,
            tooltip: self.tooltip,
            popup: self.popup,
            panel: self.panel,
        }
    }

    fn into_rect(self) -> StyledNode {
        StyledNode::Rect {
            path: self.path,
            node_key: self.node_key,
            style: self.style,
            on_click: self.on_click,
            on_hover: self.on_hover,
            tooltip: self.tooltip,
            popup: self.popup,
            panel: self.panel,
        }
    }

    /// An image reacts to no click or hover, so its actions are dropped.
    fn into_image(self, data: BinaryData, pixel_size: Size) -> StyledNode {
        StyledNode::Image {
            path: self.path,
            node_key: self.node_key,
            data,
            pixel_size,
            style: self.style,
            tooltip: self.tooltip,
            popup: self.popup,
            panel: self.panel,
        }
    }

    fn into_module(self, key: ModuleKey, options: ModuleOptions) -> StyledNode {
        StyledNode::Module {
            path: self.path,
            node_key: self.node_key,
            key,
            options,
            style: self.style,
            on_click: self.on_click,
            on_hover: self.on_hover,
            tooltip: self.tooltip,
            popup: self.popup,
            panel: self.panel,
        }
    }
}

#[must_use]
pub(crate) fn compute_pseudo_classes(
    path: &NodePath,
    resolved: Option<&ResolvedInteraction>,
) -> Vec<PseudoClass> {
    let mut pseudo_classes = Vec::new();
    if path.is_root() {
        pseudo_classes.push(PseudoClass::Root);
    }
    let Some(resolved) = resolved else {
        return pseudo_classes;
    };
    if resolved.is_hovered_or_ancestor(path) {
        pseudo_classes.push(PseudoClass::Hover);
    }
    if resolved.is_active_or_ancestor(path) {
        pseudo_classes.push(PseudoClass::Active);
    }
    // The monitor-focus fallback means "this is the bar's own root", not
    // "this is root of whatever surface it happens to be in" — a popup or
    // panel has its own root now too, and it must not pick up :focus just
    // because the underlying monitor does.
    if resolved.is_focused(path)
        || (path.is_root() && path.surface() == SurfaceSpace::Bar && resolved.is_monitor_focused())
    {
        pseudo_classes.push(PseudoClass::Focused);
    }

    pseudo_classes.extend(bar_pseudo_classes(
        resolved.bar_orientation(),
        resolved.bar_edge(),
    ));
    pseudo_classes
}

/// `:horizontal` or `:vertical` for a node of a bar that runs `orientation`, and `:edge()` when
/// it touches `edge`; none when the interaction was not made for a bar.
fn bar_pseudo_classes(orientation: Option<BarOrientation>, edge: Option<Edge>) -> Vec<PseudoClass> {
    let orientation = orientation.map(|orientation| match orientation {
        BarOrientation::Horizontal => PseudoClass::Horizontal,
        BarOrientation::Vertical => PseudoClass::Vertical,
    });
    orientation
        .into_iter()
        .chain(edge.map(PseudoClass::Edge))
        .collect()
}

/// The click handlers of a node together with its scroll action: `None` when it has neither.
fn with_scroll(click: Option<&ClickHandlers>, scroll: Option<&UiAction>) -> Option<ClickHandlers> {
    let Some(action) = scroll else {
        return click.cloned();
    };
    Some(
        click
            .cloned()
            .unwrap_or_default()
            .with_scroll(action.clone()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vdom::domain::{
        ElementSelectors, InteractedNodes, InteractionContext, Interactions, NodeRef, VNode,
    };
    use cranky_events::core::PointerButton;
    use cranky_primitives::MonitorFocus;

    /// `ResolvedInteraction::resolve` only needs to walk the tree when an
    /// anchor is non-empty; every test here captures a keyless ref, so an
    /// empty tree is a sufficient stand-in for "some surface's own root".
    fn empty_root() -> VNode {
        VNode::new_flex(
            Vec::new(),
            ElementSelectors::default(),
            Interactions::default(),
        )
    }

    #[test]
    fn test_a_scroll_action_rides_with_the_click_handlers() {
        let scroll = UiAction::Exec("scroll".to_string());
        let click = ClickHandlers::from_single(UiAction::Exec("click".to_string()));
        assert_eq!(with_scroll(None, None), None);
        assert_eq!(with_scroll(Some(&click), None), Some(click.clone()));
        let alone = with_scroll(None, Some(&scroll)).unwrap();
        assert_eq!(alone.scroll(), Some(&scroll));
        assert_eq!(alone.get(PointerButton::Left), None);
        let both = with_scroll(Some(&click), Some(&scroll)).unwrap();
        assert_eq!(both.scroll(), Some(&scroll));
        assert!(both.get(PointerButton::Left).is_some());
    }

    #[test]
    fn test_hover_does_not_cross_surface_boundary() {
        // Owner node in the bar tree; its popup's content lives in a
        // separate surface. Same numeric indices on purpose — the surface
        // is what must keep them apart.
        let owner_path = NodePath::new(SurfaceSpace::Bar, vec![0, 1]);

        let hovered_in_popup =
            NodeRef::new(Vec::new(), NodePath::new(SurfaceSpace::Popup, vec![0, 1]));
        let interaction = InteractionContext::new(
            InteractedNodes::new(Some(hovered_in_popup), None, None),
            MonitorFocus::Unfocused,
        );

        // Hovering inside the popup must not mark the bar node that owns it
        // as :hover, even though the indices happen to line up.
        let resolved_for_bar =
            ResolvedInteraction::resolve(&empty_root(), SurfaceSpace::Bar, &interaction);
        assert!(
            !compute_pseudo_classes(&owner_path, Some(&resolved_for_bar))
                .contains(&PseudoClass::Hover)
        );

        // The popup node actually under the cursor still gets :hover, and so
        // does an ancestor within the SAME surface.
        let resolved_for_popup =
            ResolvedInteraction::resolve(&empty_root(), SurfaceSpace::Popup, &interaction);
        let popup_node_path = NodePath::new(SurfaceSpace::Popup, vec![0, 1]);
        assert!(
            compute_pseudo_classes(&popup_node_path, Some(&resolved_for_popup))
                .contains(&PseudoClass::Hover)
        );

        let popup_ancestor_path = NodePath::new(SurfaceSpace::Popup, vec![0]);
        assert!(
            compute_pseudo_classes(&popup_ancestor_path, Some(&resolved_for_popup))
                .contains(&PseudoClass::Hover)
        );
    }

    #[test]
    fn test_monitor_focus_fallback_is_bar_only() {
        // is_root() is true for a popup's own root too now — the
        // monitor-focus fallback must not spuriously mark a popup/panel
        // root :focus just because the underlying monitor has focus.
        let interaction = InteractionContext::new(
            InteractedNodes::new(None, None, None),
            MonitorFocus::Focused,
        );
        let resolved = ResolvedInteraction::resolve(&empty_root(), SurfaceSpace::Bar, &interaction);

        let bar_root = NodePath::root_in(SurfaceSpace::Bar);
        assert!(compute_pseudo_classes(&bar_root, Some(&resolved)).contains(&PseudoClass::Focused));

        let popup_root = NodePath::root_in(SurfaceSpace::Popup);
        assert!(
            !compute_pseudo_classes(&popup_root, Some(&resolved)).contains(&PseudoClass::Focused)
        );

        let panel_root = NodePath::root_in(SurfaceSpace::Panel);
        assert!(
            !compute_pseudo_classes(&panel_root, Some(&resolved)).contains(&PseudoClass::Focused)
        );
    }

    #[test]
    fn test_unfocused_monitor_leaves_the_bar_root_without_focus() {
        let interaction = InteractionContext::new(
            InteractedNodes::new(None, None, None),
            MonitorFocus::Unfocused,
        );
        let resolved = ResolvedInteraction::resolve(&empty_root(), SurfaceSpace::Bar, &interaction);

        let bar_root = NodePath::root_in(SurfaceSpace::Bar);
        assert!(
            !compute_pseudo_classes(&bar_root, Some(&resolved)).contains(&PseudoClass::Focused)
        );
    }

    /// The pseudo-classes of `path` in a tree whose interaction is `interaction`.
    fn pseudo_classes_of(path: &NodePath, interaction: &InteractionContext) -> Vec<PseudoClass> {
        let resolved = ResolvedInteraction::resolve(&empty_root(), path.surface(), interaction);
        compute_pseudo_classes(path, Some(&resolved))
    }

    fn idle(edge: Edge) -> InteractionContext {
        InteractionContext::new(
            InteractedNodes::new(None, None, None),
            MonitorFocus::Unfocused,
        )
        .with_bar_edge(edge)
    }

    #[test]
    fn test_a_vertical_bar_marks_every_node_of_every_surface_vertical_and_with_its_edge() {
        let interaction = idle(Edge::Right);
        for surface in [SurfaceSpace::Bar, SurfaceSpace::Popup, SurfaceSpace::Panel] {
            let path = NodePath::new(surface, vec![0, 1]);
            assert_eq!(
                pseudo_classes_of(&path, &interaction),
                [PseudoClass::Vertical, PseudoClass::Edge(Edge::Right)],
                "{surface:?}"
            );
        }
    }

    #[test]
    fn test_a_horizontal_bar_marks_its_nodes_horizontal() {
        let path = NodePath::new(SurfaceSpace::Bar, vec![0]);
        assert_eq!(
            pseudo_classes_of(&path, &idle(Edge::Bottom)),
            [PseudoClass::Horizontal, PseudoClass::Edge(Edge::Bottom)]
        );
    }

    #[test]
    fn test_an_interaction_made_for_no_bar_marks_no_orientation_or_edge() {
        let interaction = InteractionContext::new(
            InteractedNodes::new(None, None, None),
            MonitorFocus::Unfocused,
        );
        let path = NodePath::new(SurfaceSpace::Bar, vec![0]);
        assert_eq!(pseudo_classes_of(&path, &interaction), []);
    }

    #[test]
    fn test_bar_pseudo_classes_come_with_the_interactive_ones() {
        let path = NodePath::new(SurfaceSpace::Bar, vec![0]);
        let interaction = InteractionContext::new(
            InteractedNodes::new(Some(NodeRef::new(Vec::new(), path.clone())), None, None),
            MonitorFocus::Unfocused,
        )
        .with_bar_edge(Edge::Left);
        assert_eq!(
            pseudo_classes_of(&path, &interaction),
            [
                PseudoClass::Hover,
                PseudoClass::Vertical,
                PseudoClass::Edge(Edge::Left)
            ]
        );
    }

    #[test]
    fn test_hovered_active_and_focused_nodes_each_get_their_own_pseudo_class() {
        let bar = |index: usize| NodePath::new(SurfaceSpace::Bar, vec![index]);
        let interaction = InteractionContext::new(
            InteractedNodes::new(
                Some(NodeRef::new(Vec::new(), bar(0))),
                Some(NodeRef::new(Vec::new(), bar(1))),
                Some(NodeRef::new(Vec::new(), bar(2))),
            ),
            MonitorFocus::Unfocused,
        );
        let resolved = ResolvedInteraction::resolve(&empty_root(), SurfaceSpace::Bar, &interaction);

        assert_eq!(
            compute_pseudo_classes(&bar(0), Some(&resolved)),
            [PseudoClass::Hover]
        );
        assert_eq!(
            compute_pseudo_classes(&bar(1), Some(&resolved)),
            [PseudoClass::Active]
        );
        assert_eq!(
            compute_pseudo_classes(&bar(2), Some(&resolved)),
            [PseudoClass::Focused]
        );
    }
}
