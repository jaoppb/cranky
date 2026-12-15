//! Popups, panels and tooltips: their identities, styled content and nesting chains.
use crate::layout_engine::domain::styled_node::StyledNode;
use crate::vdom::domain::{AnchorDirection, PanelSurface, PopupOffset};
use cranky_primitives::geometry::Rect;
use cranky_primitives::{BarName, ModuleId, MonitorId};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::HashSet;
use thiserror::Error;

/// Identifies an open popup or panel by the module that owns it and the monitor it shows on.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PopupTarget {
    bar: BarName,
    module_id: ModuleId,
    monitor_id: MonitorId,
}

impl PopupTarget {
    /// The target of the popup or panel `module_id` owns on `monitor_id`, in the bar `main` until
    /// [`with_bar`](Self::with_bar) names another.
    #[must_use]
    pub fn new(module_id: ModuleId, monitor_id: MonitorId) -> Self {
        Self {
            bar: BarName::main(),
            module_id,
            monitor_id,
        }
    }

    /// Names the bar the owner belongs to, whose surface on the monitor the popup opens from.
    #[must_use]
    pub fn with_bar(mut self, bar: BarName) -> Self {
        self.bar = bar;
        self
    }

    /// The bar of the module that owns the popup or panel.
    #[must_use]
    pub const fn bar(&self) -> &BarName {
        &self.bar
    }

    /// The module that owns the popup or panel.
    #[must_use]
    pub const fn module_id(&self) -> ModuleId {
        self.module_id
    }

    /// The monitor the popup or panel is on.
    #[must_use]
    pub const fn monitor_id(&self) -> &MonitorId {
        &self.monitor_id
    }
}

/// Identifies one floating surface, the key under which it is shown, nested and hidden.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FloatingKind {
    /// The single tooltip surface.
    Tooltip,
    /// The popup owned by the target module on the target monitor.
    Popup(PopupTarget),
    /// The panel owned by the target module on the target monitor.
    Panel(PopupTarget),
}

/// A popup being opened and its own ancestor chain (decision 7), nearest first: opening it
/// never closes itself nor any popup it lives inside.
#[derive(Debug, Clone, Copy)]
pub struct OpeningPopup<'a> {
    target: &'a PopupTarget,
    ancestors: &'a [PopupTarget],
}

impl<'a> OpeningPopup<'a> {
    /// Checks `target` against the surfaces it nests inside.
    #[must_use]
    pub const fn new(target: &'a PopupTarget, ancestors: &'a [PopupTarget]) -> Self {
        Self { target, ancestors }
    }
}

/// Decides which open popups a newly opened one closes, per the configured `PopupBehavior`.
#[derive(Debug)]
pub struct PopupExclusivity;

impl PopupExclusivity {
    /// `opening`'s ancestors are its own ancestor chain (decision 7): opening a
    /// nested popup must never dismiss the popup it lives inside, under any
    /// `PopupBehavior`, so they're excluded from every arm up front rather
    /// than repeating the exclusion four times.
    #[must_use]
    pub fn compute_conflicts(
        active_popups: &[PopupTarget],
        opening: OpeningPopup<'_>,
        behavior: cranky_config::domain::PopupBehavior,
    ) -> Vec<PopupTarget> {
        let OpeningPopup { target, ancestors } = opening;
        let candidates = active_popups
            .iter()
            .filter(|popup| *popup != target && !ancestors.contains(popup));
        match behavior {
            cranky_config::domain::PopupBehavior::PerModuleAndMonitor => candidates
                .filter(|popup| {
                    popup.module_id() == target.module_id()
                        && popup.monitor_id() == target.monitor_id()
                })
                .cloned()
                .collect(),
            cranky_config::domain::PopupBehavior::PerModule => candidates
                .filter(|popup| popup.module_id() == target.module_id())
                .cloned()
                .collect(),
            cranky_config::domain::PopupBehavior::PerMonitor => candidates
                .filter(|popup| popup.monitor_id() == target.monitor_id())
                .cloned()
                .collect(),
            cranky_config::domain::PopupBehavior::Global => candidates.cloned().collect(),
        }
    }
}

/// A floating surface's parent link forms a cycle — nesting is unrestricted
/// (decision 7), but a chain can never loop back on itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("popup nesting cycle detected")]
pub struct PopupCycle;

/// Walks `start`'s parent chain via `parent_of`, returning every ancestor
/// nearest-first.
///
/// `parent_of` is the direct-parent link a `FloatingKind` was opened with.
/// The result never includes `start` itself.
///
/// # Errors
///
/// Returns `PopupCycle` if the walk revisits a kind already seen — the same
/// "walk the chain, reject a repeat" shape `AppState::would_cycle` already
/// uses for lazy module spawns, just over `FloatingKind` parentage instead
/// of `ModuleId` parentage. No depth cap (decision 12/non-goals): only a
/// genuine cycle is rejected.
pub fn ancestors(
    start: &FloatingKind,
    parent_of: impl Fn(&FloatingKind) -> Option<FloatingKind>,
) -> Result<Vec<FloatingKind>, PopupCycle> {
    let mut seen: HashSet<FloatingKind> = HashSet::from([start.clone()]);
    let mut result = Vec::new();
    let mut current = start.clone();
    while let Some(parent) = parent_of(&current) {
        if !seen.insert(parent.clone()) {
            return Err(PopupCycle);
        }
        result.push(parent.clone());
        current = parent;
    }
    Ok(result)
}

/// Every descendant of `root` among `links`, ordered deepest-first.
///
/// Each pair in `links` is a floating surface's own kind and the direct
/// parent it was opened with. Deepest-first is the order a nested chain
/// must be torn down in, since destroying a non-topmost `xdg_popup` is a
/// protocol error. The result never includes `root` itself; the caller
/// destroys that last.
#[must_use]
pub fn descendants_deepest_first(
    root: &FloatingKind,
    links: &[(FloatingKind, Option<FloatingKind>)],
) -> Vec<FloatingKind> {
    let mut by_depth: Vec<(usize, FloatingKind)> = Vec::new();
    let mut frontier = vec![root.clone()];
    let mut depth = 0usize;
    while !frontier.is_empty() {
        depth = depth.saturating_add(1);
        let next = children_of_any(&frontier, links);
        by_depth.extend(next.iter().map(|kind| (depth, kind.clone())));
        frontier = next;
    }
    by_depth.sort_by_key(|(depth, _)| Reverse(*depth));
    by_depth.into_iter().map(|(_, kind)| kind).collect()
}

/// Every kind in `links` whose direct parent is one of `parents`, in `links` order.
fn children_of_any(
    parents: &[FloatingKind],
    links: &[(FloatingKind, Option<FloatingKind>)],
) -> Vec<FloatingKind> {
    links
        .iter()
        .filter(|(_, parent)| {
            parent
                .as_ref()
                .is_some_and(|parent_kind| parents.contains(parent_kind))
        })
        .map(|(kind, _)| kind.clone())
        .collect()
}

/// A popup's styled content with its requested anchor side (not yet used for placement) and
/// optional offset.
#[derive(Debug, Clone, PartialEq)]
pub struct StyledPopup {
    content: Box<StyledNode>,
    anchor_direction: AnchorDirection,
    offset: Option<PopupOffset>,
}

impl StyledPopup {
    /// Gathers a popup's content, anchor direction, offset and embedding.
    #[must_use]
    pub const fn new(
        content: Box<StyledNode>,
        anchor_direction: AnchorDirection,
        offset: Option<PopupOffset>,
    ) -> Self {
        Self {
            content,
            anchor_direction,
            offset,
        }
    }

    #[must_use]
    pub(crate) fn content(&self) -> &StyledNode {
        &self.content
    }

    /// The shift of the popup from its anchor, if the module asked for one.
    #[must_use]
    pub const fn offset(&self) -> Option<PopupOffset> {
        self.offset
    }
}

/// A layer-shell panel's styled content with the surface placement it asks for: layer, anchor
/// edges, margin, exclusive zone and keyboard mode.
#[derive(Debug, Clone, PartialEq)]
pub struct StyledPanel {
    content: Box<StyledNode>,
    surface: PanelSurface,
}

impl StyledPanel {
    /// A panel showing `content` on `surface`.
    #[must_use]
    pub const fn new(content: Box<StyledNode>, surface: PanelSurface) -> Self {
        Self { content, surface }
    }

    #[must_use]
    pub(crate) fn content(&self) -> &StyledNode {
        &self.content
    }
}

/// A popup that has an anchor, with the rect it is anchored to.
#[derive(Debug, Clone, PartialEq)]
pub struct AnchoredPopup<'a> {
    anchor_rect: Rect,
    popup: &'a StyledPopup,
}

impl<'a> AnchoredPopup<'a> {
    #[must_use]
    pub(crate) const fn new(anchor_rect: Rect, popup: &'a StyledPopup) -> Self {
        Self { anchor_rect, popup }
    }

    /// The rect the popup is anchored to.
    #[must_use]
    pub const fn anchor_rect(&self) -> &Rect {
        &self.anchor_rect
    }

    /// The popup's spec.
    #[must_use]
    pub const fn popup(&self) -> &'a StyledPopup {
        self.popup
    }

    /// The popup's laid-out content.
    #[must_use]
    pub fn layout(&self) -> &'a StyledNode {
        self.popup.content()
    }
}

/// A panel that is open, with its content.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivePanel<'a> {
    panel: &'a StyledPanel,
}

impl<'a> ActivePanel<'a> {
    #[must_use]
    pub(crate) const fn new(panel: &'a StyledPanel) -> Self {
        Self { panel }
    }

    /// The panel's laid-out content.
    #[must_use]
    pub fn layout(&self) -> &'a StyledNode {
        self.panel.content()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::PopupBehavior;
    use cranky_primitives::{BarName, ModuleId, MonitorId};

    #[test]
    fn test_popup_target_and_exclusivity() {
        let (module_a, module_b) = (ModuleId::new(1), ModuleId::new(2));
        let (screen_a, screen_b) = (MonitorId::new("DP-1"), MonitorId::new("DP-2"));
        let p1_1 = PopupTarget::new(module_a, screen_a.clone());
        let p1_2 = PopupTarget::new(module_a, screen_b.clone());
        let p2_1 = PopupTarget::new(module_b, screen_a.clone());
        let p2_2 = PopupTarget::new(module_b, screen_b);
        assert_eq!((p1_1.module_id(), p1_1.monitor_id()), (module_a, &screen_a));

        let active = vec![p1_1.clone(), p1_2.clone(), p2_1.clone(), p2_2.clone()];
        let conflicts = |behavior| {
            PopupExclusivity::compute_conflicts(&active, OpeningPopup::new(&p1_1, &[]), behavior)
        };
        // 1. PerModuleAndMonitor (no other popups for module_a on screen_a)
        assert_eq!(
            conflicts(PopupBehavior::PerModuleAndMonitor),
            Vec::<PopupTarget>::new()
        );
        // 2. PerModule (module_a on screen_b conflicts, but not p1_1 itself)
        assert_eq!(conflicts(PopupBehavior::PerModule), vec![p1_2.clone()]);
        // 3. PerMonitor (module_b on screen_a conflicts, but not p1_1 itself)
        assert_eq!(conflicts(PopupBehavior::PerMonitor), vec![p2_1.clone()]);
        // 4. Global (all other active popups conflict)
        assert_eq!(conflicts(PopupBehavior::Global), vec![p1_2, p2_1, p2_2]);
    }

    #[test]
    fn test_popups_of_every_bar_count_for_global_and_per_monitor_but_per_module_is_per_instance() {
        // The same module placed in two bars is two instances, so two module ids.
        let screen = MonitorId::new("DP-1");
        let side = BarName::new("side").expect("a valid bar name");
        let in_main = PopupTarget::new(ModuleId::new(1), screen.clone());
        let in_side = PopupTarget::new(ModuleId::new(2), screen).with_bar(side);
        let active = vec![in_side.clone()];
        let conflicts = |behavior| {
            PopupExclusivity::compute_conflicts(&active, OpeningPopup::new(&in_main, &[]), behavior)
        };

        assert_eq!(conflicts(PopupBehavior::Global), vec![in_side.clone()]);
        assert_eq!(conflicts(PopupBehavior::PerMonitor), vec![in_side]);
        let none = Vec::<PopupTarget>::new();
        assert_eq!(conflicts(PopupBehavior::PerModule), none);
        assert_eq!(conflicts(PopupBehavior::PerModuleAndMonitor), none);
    }

    #[test]
    fn test_compute_conflicts_never_returns_an_ancestor() {
        // Decision 7: opening a nested popup must never dismiss the popup it
        // lives inside, under any PopupBehavior — even Global, which otherwise
        // conflicts with everything else active.
        let screen = MonitorId::new("DP-1");
        let parent = PopupTarget::new(ModuleId::new(1), screen.clone());
        let child = PopupTarget::new(ModuleId::new(2), screen.clone());
        let unrelated = PopupTarget::new(ModuleId::new(3), screen);
        let active = vec![parent.clone(), unrelated.clone()];
        let ancestors = vec![parent.clone()];
        let opening = OpeningPopup::new(&child, &ancestors);
        let conflicts = |behavior| PopupExclusivity::compute_conflicts(&active, opening, behavior);

        for behavior in [
            PopupBehavior::PerModuleAndMonitor,
            PopupBehavior::PerModule,
            PopupBehavior::PerMonitor,
            PopupBehavior::Global,
        ] {
            let found = conflicts(behavior);
            assert!(
                !found.contains(&parent),
                "{behavior:?} must never return an ancestor"
            );
        }
        // Global still catches the unrelated, non-ancestor popup.
        assert_eq!(conflicts(PopupBehavior::Global), vec![unrelated]);
    }

    #[test]
    fn test_ancestors_walks_the_chain_nearest_first() {
        let topmost =
            FloatingKind::Popup(PopupTarget::new(ModuleId::new(1), MonitorId::new("DP-1")));
        let middle =
            FloatingKind::Popup(PopupTarget::new(ModuleId::new(2), MonitorId::new("DP-1")));
        let innermost =
            FloatingKind::Popup(PopupTarget::new(ModuleId::new(3), MonitorId::new("DP-1")));

        // innermost's parent is middle, middle's parent is topmost, topmost has no parent.
        let links = [
            (innermost.clone(), Some(middle.clone())),
            (middle.clone(), Some(topmost.clone())),
        ];
        let parent_of = |child: &FloatingKind| {
            links
                .iter()
                .find(|(kind, _)| kind == child)
                .and_then(|(_, parent)| parent.clone())
        };

        let result = ancestors(&innermost, parent_of).expect("no cycle");
        assert_eq!(result, vec![middle, topmost]);
    }

    #[test]
    fn test_ancestors_rejects_a_cycle() {
        let first = FloatingKind::Popup(PopupTarget::new(ModuleId::new(1), MonitorId::new("DP-1")));
        let second =
            FloatingKind::Popup(PopupTarget::new(ModuleId::new(2), MonitorId::new("DP-1")));

        // first's parent is second, second's parent is first: a cycle.
        let links = [
            (first.clone(), Some(second.clone())),
            (second, Some(first.clone())),
        ];
        let parent_of = |child: &FloatingKind| {
            links
                .iter()
                .find(|(kind, _)| kind == child)
                .and_then(|(_, parent)| parent.clone())
        };

        assert_eq!(ancestors(&first, parent_of), Err(PopupCycle));
    }

    #[test]
    fn test_descendants_deepest_first_orders_a_three_level_chain() {
        let root = FloatingKind::Popup(PopupTarget::new(ModuleId::new(1), MonitorId::new("DP-1")));
        let mid = FloatingKind::Popup(PopupTarget::new(ModuleId::new(2), MonitorId::new("DP-1")));
        let leaf = FloatingKind::Popup(PopupTarget::new(ModuleId::new(3), MonitorId::new("DP-1")));
        let unrelated =
            FloatingKind::Popup(PopupTarget::new(ModuleId::new(4), MonitorId::new("DP-1")));

        let links = vec![
            (mid.clone(), Some(root.clone())),
            (leaf.clone(), Some(mid.clone())),
            (unrelated, None),
        ];

        let result = descendants_deepest_first(&root, &links);
        assert_eq!(result, vec![leaf, mid]);
    }

    /// Siblings at one depth keep the order of `links`, and every child of any node at the depth
    /// above is found.
    #[test]
    fn test_descendants_deepest_first_keeps_link_order_within_a_depth() {
        let kind =
            |id| FloatingKind::Popup(PopupTarget::new(ModuleId::new(id), MonitorId::new("DP-1")));
        let (root, first, second, under_second, under_first) =
            (kind(1), kind(2), kind(3), kind(4), kind(5));

        // `under_first` comes first in `links` though its parent comes second at the depth above,
        // so walking the parents instead of `links` would swap the deepest two.
        let links = vec![
            (under_first.clone(), Some(first.clone())),
            (second.clone(), Some(root.clone())),
            (first.clone(), Some(root.clone())),
            (under_second.clone(), Some(second.clone())),
        ];

        let result = descendants_deepest_first(&root, &links);
        assert_eq!(result, vec![under_first, under_second, second, first]);
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;
    use crate::vdom::domain::{ExclusiveZone, KeyboardInteractivity, PanelAnchor, PanelLayer};
    use cranky_config::domain::MarginConfig;

    impl StyledPopup {
        #[must_use]
        pub(crate) const fn anchor_direction(&self) -> AnchorDirection {
            self.anchor_direction
        }
    }

    impl StyledPanel {
        #[must_use]
        pub(crate) const fn layer(&self) -> PanelLayer {
            self.surface.layer()
        }

        #[must_use]
        pub(crate) const fn anchor(&self) -> PanelAnchor {
            self.surface.anchor()
        }

        #[must_use]
        pub(crate) const fn margin(&self) -> &MarginConfig {
            self.surface.margin()
        }

        #[must_use]
        pub(crate) const fn exclusive_zone(&self) -> ExclusiveZone {
            self.surface.exclusive_zone()
        }

        #[must_use]
        pub(crate) const fn keyboard(&self) -> KeyboardInteractivity {
            self.surface.keyboard()
        }
    }
}
