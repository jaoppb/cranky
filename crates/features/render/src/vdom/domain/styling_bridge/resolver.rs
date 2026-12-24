//! Resolves a `VNode` tree's CSS into styled nodes one surface at a time, and the floating
//! contents a node owns — tooltip, popup and panel — each as the root of its own surface tree.
use super::anchor::ResolvedInteraction;
use super::mapper::{
    SliderLook, StyledFloating, StyledParts, compute_pseudo_classes, map_to_styled_node,
};
use crate::layout_engine::domain::{StyledNode, StyledPanel, StyledPopup};
use crate::styling::domain::{
    BarElement, ClassNameList, ComputedStyle, ElementIdentity, ElementQuery, Emptiness,
    InheritedStyle, PseudoClass, SiblingPosition,
};
use crate::styling::ports::StyleResolverPort;
use crate::vdom::domain::{InteractionContext, NodePath, SurfaceSpace, VNode, VNodeKind};
use cranky_primitives::BarVariant;

/// One surface tree's styling pass: the resolver every node's CSS comes from, the raw
/// interaction context (so a floating child can re-resolve its own `ResolvedInteraction` against
/// its own tree below) and the interaction already resolved against *this* surface's tree (what
/// pseudo-class computation for its nodes uses). Each floating kind starts a pass of its own.
#[derive(Clone, Copy)]
struct SurfacePass<'a> {
    resolver: &'a dyn StyleResolverPort,
    bar: &'a BarVariant,
    ctx: Option<&'a InteractionContext>,
    tree: TreeRole,
    resolved: Option<&'a ResolvedInteraction>,
}

impl<'a> SurfacePass<'a> {
    /// The same pass over another surface tree, whose interaction was resolved as `resolved`.
    const fn on_tree(self, resolved: Option<&'a ResolvedInteraction>) -> Self {
        Self { resolved, ..self }
    }
}

/// What a parent hands each child it resolves: the child's path, its position among its
/// siblings, the parent's own query (for descendant and child selectors) and the style the child
/// inherits. A surface root gets a fresh one.
struct ChildSite<'a> {
    path: &'a NodePath,
    position: SiblingPosition,
    parent: Option<&'a ElementQuery<'a>>,
    inherited: &'a InheritedStyle,
}

/// What a resolved node hands its children: its path, its own query (for descendant and child
/// selectors) and what they inherit — its own resolved style (color/font-size/custom properties),
/// after its own cascade (including inheritance from further up) was applied.
struct ParentSite<'a> {
    path: &'a NodePath,
    query: &'a ElementQuery<'a>,
    inherited: &'a InheritedStyle,
}

/// Where a module's tree sits, which decides whether the `bar` selector matches its top element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TreeRole {
    /// The root module of a bar: `bar` matches the top element it draws on the bar.
    BarRoot,
    /// A module another module places or embeds, which `bar` never matches.
    #[default]
    Placed,
}

/// What one module's styling pass resolves with.
///
/// The resolver its CSS comes from, the bar the module belongs to (every module node it embeds is
/// keyed with it) and, when there is one, the pointer interaction that drives pseudo-classes.
#[derive(Clone, Copy)]
pub struct StylePass<'a> {
    resolver: &'a dyn StyleResolverPort,
    bar: &'a BarVariant,
    interaction: Option<&'a InteractionContext>,
    tree: TreeRole,
}

impl std::fmt::Debug for StylePass<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StylePass")
            .field("bar", &self.bar)
            .finish_non_exhaustive()
    }
}

impl<'a> StylePass<'a> {
    /// A pass for a module of `bar` whose CSS `resolver` resolves, with no interaction.
    #[must_use]
    pub const fn new(resolver: &'a dyn StyleResolverPort, bar: &'a BarVariant) -> Self {
        Self {
            resolver,
            bar,
            interaction: None,
            tree: TreeRole::Placed,
        }
    }

    /// This pass over a tree that sits where `tree` says.
    #[must_use]
    pub const fn with_tree_role(mut self, tree: TreeRole) -> Self {
        self.tree = tree;
        self
    }

    /// This pass with the pointer `interaction` that drives `:hover`, `:active` and `:focus`.
    #[must_use]
    pub const fn with_interaction(mut self, interaction: Option<&'a InteractionContext>) -> Self {
        self.interaction = interaction;
        self
    }
}

impl VNode {
    /// Resolves the style of this node and everything under it as `pass` says.
    #[must_use]
    pub fn resolve_styles(&self, pass: &StylePass<'_>) -> StyledNode {
        let interaction = pass.interaction;
        let resolved_interaction =
            interaction.map(|ctx| ResolvedInteraction::resolve(self, SurfaceSpace::Bar, ctx));
        self.resolve_styles_recursive(
            SurfacePass {
                resolver: pass.resolver,
                bar: pass.bar,
                ctx: interaction,
                tree: pass.tree,
                resolved: resolved_interaction.as_ref(),
            },
            &ChildSite {
                path: &NodePath::root_in(SurfaceSpace::Bar),
                position: SiblingPosition::root(),
                parent: None,
                inherited: &InheritedStyle::default(),
            },
        )
    }

    fn resolve_styles_recursive(&self, pass: SurfacePass<'_>, site: &ChildSite<'_>) -> StyledNode {
        let pseudo_classes = compute_pseudo_classes(site.path, pass.resolved);
        let query = self
            .element_query(site, &pseudo_classes)
            .with_bar_element(bar_element(pass.tree, site.path));
        let (matched_style, child_inherited) = pass.resolver.resolve_style(&query, site.inherited);
        let mut style = self.kind_default_style();
        style.merge_with(&matched_style);
        let floating = self.resolve_floating(pass, &query);
        let owner = ParentSite {
            path: site.path,
            query: &query,
            inherited: &child_inherited,
        };
        let children = self.resolve_children(pass, &owner);
        map_to_styled_node(
            self,
            site.path,
            StyledParts {
                bar: pass.bar,
                style,
                floating,
                children,
                slider: self.resolve_slider_look(pass, &owner),
            },
        )
    }

    /// The look of a slider: the styles of its `fill` and `handle` parts, each resolved as a child
    /// element of that tag below the slider (so `.volume::fill` and `.volume > fill` select the
    /// same part), and how far along its range the pointer drags it. `None` for a node that is
    /// not a slider.
    fn resolve_slider_look(
        &self,
        pass: SurfacePass<'_>,
        owner: &ParentSite<'_>,
    ) -> Option<SliderLook> {
        let VNodeKind::Progress {
            slider: Some(_), ..
        } = self.kind()
        else {
            return None;
        };
        let part = |tag: &str| {
            let query =
                ElementQuery::new(ElementIdentity::new(tag, None, &[]), &[], Some(owner.query));
            pass.resolver.resolve_style(&query, owner.inherited).0
        };
        Some(SliderLook {
            fill: part("fill"),
            handle: part("handle"),
            dragged_fraction: pass
                .resolved
                .and_then(|resolved| resolved.dragged_fraction(owner.path)),
        })
    }

    /// What this node's selectors are matched with at `site`, given its active pseudo-classes.
    fn element_query<'a>(
        &'a self,
        site: &ChildSite<'a>,
        pseudo_classes: &'a [PseudoClass],
    ) -> ElementQuery<'a> {
        let classes = self.class_names().map_or(&[][..], ClassNameList::as_slice);
        ElementQuery::new(
            ElementIdentity::new(self.tag().as_str(), self.element_id(), classes),
            pseudo_classes,
            site.parent,
        )
        .with_structural_context(site.position, Emptiness::from(self.is_empty()))
    }

    /// The style a node of this kind starts from before its matched rules are laid over it.
    fn kind_default_style(&self) -> ComputedStyle {
        match self.kind() {
            VNodeKind::Flex { .. } => ComputedStyle::default_for_flex(),
            VNodeKind::Grid { .. } => ComputedStyle::default_for_grid(),
            _ => ComputedStyle::default(),
        }
    }

    /// Resolves each child in order, at its index among its siblings below `owner`.
    fn resolve_children(&self, pass: SurfacePass<'_>, owner: &ParentSite<'_>) -> Vec<StyledNode> {
        let children = self.children();
        let total = children.len();
        children
            .iter()
            .enumerate()
            .map(|(index, child)| {
                child.resolve_styles_recursive(
                    pass,
                    &ChildSite {
                        path: &owner.path.child(index),
                        position: SiblingPosition::new(index, total),
                        parent: Some(owner.query),
                        inherited: owner.inherited,
                    },
                )
            })
            .collect()
    }
}

/// Only the top element of a bar root's tree on the bar is the bar: a tooltip, popup or panel is
/// a tree of its own.
fn bar_element(tree: TreeRole, path: &NodePath) -> BarElement {
    if tree == TreeRole::BarRoot && path.is_root() && path.surface() == SurfaceSpace::Bar {
        BarElement::Root
    } else {
        BarElement::Other
    }
}

/// The root of a floating surface's own tree: which surface, and the parent query its
/// selectors see (if any). A root inherits nothing: its style starts fresh.
struct SurfaceRoot<'a> {
    surface: SurfaceSpace,
    parent: Option<&'a ElementQuery<'a>>,
}

impl VNode {
    /// Resolves the tooltip, popup and panel contents. Each floating kind gets its own surface
    /// root rather than descending from this node's path — a popup, panel, or tooltip is a
    /// different tree from the one that owns it, not a subtree of it, so its nodes must not be
    /// ancestor-matched (`starts_with`) against the owner's. Each content also inherits fresh,
    /// rather than picking up the owning element's color/font.
    fn resolve_floating(&self, pass: SurfacePass<'_>, query: &ElementQuery<'_>) -> StyledFloating {
        StyledFloating {
            tooltip: self.resolve_tooltip(pass),
            popup: self.resolve_popup(pass, query),
            panel: self.resolve_panel(pass, query),
        }
    }

    /// The tooltip content, a root for selector matching with no parent query.
    fn resolve_tooltip(&self, pass: SurfacePass<'_>) -> Option<Box<StyledNode>> {
        self.tooltip().map(|tooltip_node| {
            let root = SurfaceRoot {
                surface: SurfaceSpace::Tooltip,
                parent: None,
            };
            Box::new(tooltip_node.resolve_as_surface_root(pass, &root))
        })
    }

    /// The popup content, matched with its owner's `query` as its parent, and the popup's
    /// placement.
    fn resolve_popup(
        &self,
        pass: SurfacePass<'_>,
        query: &ElementQuery<'_>,
    ) -> Option<StyledPopup> {
        self.popup().map(|popup_spec| {
            let root = SurfaceRoot {
                surface: SurfaceSpace::Popup,
                parent: Some(query),
            };
            let content = Box::new(popup_spec.content().resolve_as_surface_root(pass, &root));
            StyledPopup::new(content, popup_spec.anchor_direction(), popup_spec.offset())
        })
    }

    /// The panel content, matched with its owner's `query` as its parent, and the panel's
    /// surface.
    fn resolve_panel(
        &self,
        pass: SurfacePass<'_>,
        query: &ElementQuery<'_>,
    ) -> Option<StyledPanel> {
        self.panel().map(|panel_spec| {
            let root = SurfaceRoot {
                surface: SurfaceSpace::Panel,
                parent: Some(query),
            };
            let content = Box::new(panel_spec.content().resolve_as_surface_root(pass, &root));
            StyledPanel::new(content, panel_spec.surface())
        })
    }

    /// Resolves this node as the root of `root.surface`'s own tree, against the interaction
    /// resolved for that tree.
    fn resolve_as_surface_root(&self, pass: SurfacePass<'_>, root: &SurfaceRoot<'_>) -> StyledNode {
        let resolved = pass
            .ctx
            .map(|ctx| ResolvedInteraction::resolve(self, root.surface, ctx));
        self.resolve_styles_recursive(
            pass.on_tree(resolved.as_ref()),
            &ChildSite {
                path: &NodePath::root_in(root.surface),
                position: SiblingPosition::root(),
                parent: root.parent,
                inherited: &InheritedStyle::default(),
            },
        )
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl<'a> StylePass<'a> {
        #[must_use]
        pub(crate) fn for_main_bar(resolver: &'a dyn StyleResolverPort) -> Self {
            static MAIN: std::sync::LazyLock<BarVariant> =
                std::sync::LazyLock::new(|| BarVariant::of_bar(cranky_primitives::BarName::main()));
            Self::new(resolver, &MAIN)
        }
    }
}
