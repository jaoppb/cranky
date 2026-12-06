//! Vocabulary the layout engine, the registry and the Wayland adapter share for embedding child
//! modules and sizing them.
//!
//! It holds the layout descriptors and size reports of child modules, their keys and embedding
//! sites, the bounds an embedder resolves, and the surface a module is laid out on.
use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::geometry::{Rect, Size};
use super::ids::{ModuleId, ModuleInstanceId, ModuleName};
use super::options::ModuleOptions;

/// Strongly-typed layout descriptor for a child module in a container
#[derive(Debug, Clone, PartialEq)]
pub struct ChildModuleLayout {
    key: ModuleKey,
    bounds: ChildBounds,
    /// Whatever options the embedding `ui.module(name, { ... })` call passed
    /// — carried through so a lazy spawn (no config stanza) can `init()` the
    /// actor with them, the same way a config-declared module would.
    options: ModuleOptions,
    /// Which tree this child was embedded in — the bar's own tree, or one of
    /// the three floating kinds. Decides which physical Wayland surface the
    /// child's own subsurface is parented to.
    surface: LayoutSurface,
}

impl ChildModuleLayout {
    /// Lays out the module `key` at `bounds` in the tree of `surface`, with no options until
    /// `with_options` passes the embedding call's.
    #[must_use]
    pub(crate) fn new(key: ModuleKey, bounds: ChildBounds, surface: LayoutSurface) -> Self {
        Self {
            key,
            bounds,
            options: ModuleOptions::default(),
            surface,
        }
    }

    /// This layout with the options the embedding `ui.module(name, { ... })` call passed.
    #[must_use]
    pub(crate) fn with_options(mut self, options: ModuleOptions) -> Self {
        self.options = options;
        self
    }

    #[must_use]
    pub(crate) const fn key(&self) -> &ModuleKey {
        &self.key
    }

    /// The rect this child occupies in its parent's tree and the size constraint the parent's
    /// CSS placed on it.
    #[must_use]
    pub(crate) const fn bounds(&self) -> ChildBounds {
        self.bounds
    }

    #[must_use]
    pub(crate) const fn options(&self) -> &ModuleOptions {
        &self.options
    }

    #[must_use]
    pub(crate) const fn surface(&self) -> LayoutSurface {
        self.surface
    }
}

/// What a child module has reported to its embedder.
///
/// `size` is intrinsic (laid out with no pin, so it never depends on the
/// width the parent chose); `settled_width` is the width it was last laid
/// out at once a parent pinned one. The parent measures with `size` and gates a floating surface on
/// `settled_width`, so the child's pixels are never shown at a stale width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChildReport {
    size: Size,
    settled_width: Option<u32>,
}

impl ChildReport {
    #[must_use]
    pub(crate) const fn new(size: Size, settled_width: Option<u32>) -> Self {
        Self {
            size,
            settled_width,
        }
    }

    #[must_use]
    pub(crate) const fn size(&self) -> &Size {
        &self.size
    }

    #[must_use]
    pub(crate) const fn settled_width(&self) -> Option<u32> {
        self.settled_width
    }
}

/// Strongly-typed map of child module reports per monitor
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChildSizesMap(HashMap<ModuleKey, ChildReport>);

impl ChildSizesMap {
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new() -> Self {
        Self(HashMap::new())
    }

    #[cfg(test)]
    pub(crate) fn insert(&mut self, key: ModuleKey, size: Size) {
        self.insert_report(key, ChildReport::new(size, None));
    }

    pub(crate) fn insert_report(&mut self, key: ModuleKey, report: ChildReport) {
        self.0.insert(key, report);
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn get(&self, key: &ModuleKey) -> Option<&Size> {
        self.0.get(key).map(ChildReport::size)
    }

    #[must_use]
    pub(crate) fn get_by_name_or_key(
        &self,
        name: &ModuleName,
        instance_id: Option<&ModuleInstanceId>,
    ) -> Option<&Size> {
        self.report_by_name_or_key(name, instance_id)
            .map(ChildReport::size)
    }

    #[must_use]
    pub(crate) fn report_by_name_or_key(
        &self,
        name: &ModuleName,
        instance_id: Option<&ModuleInstanceId>,
    ) -> Option<&ChildReport> {
        let key = ModuleKey::new(name.clone(), instance_id.cloned());
        self.0
            .get(&key)
            .or_else(|| instance_id.and_then(|_| self.0.get(&ModuleKey::new(name.clone(), None))))
    }
}

/// Strongly-typed key identifying a module invocation (name + optional instance ID)
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModuleKey {
    name: ModuleName,
    instance_id: Option<ModuleInstanceId>,
}

impl ModuleKey {
    #[must_use]
    pub(crate) const fn new(name: ModuleName, instance_id: Option<ModuleInstanceId>) -> Self {
        Self { name, instance_id }
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn from_name(name: impl Into<ModuleName>) -> Self {
        Self {
            name: name.into(),
            instance_id: None,
        }
    }

    #[must_use]
    pub(crate) const fn name(&self) -> &ModuleName {
        &self.name
    }

    #[must_use]
    pub(crate) const fn instance_id(&self) -> Option<&ModuleInstanceId> {
        self.instance_id.as_ref()
    }
}

impl fmt::Display for ModuleKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(id) = &self.instance_id {
            write!(f, "{}:{id}", self.name)
        } else {
            write!(f, "{}", self.name)
        }
    }
}

/// The identity of one embedding site: a `ModuleKey` (name + instance) as
/// invoked by a specific parent, or `None` for the root, which has none.
///
/// Two parents embedding a module of the same name are two different sites
/// — and, once minted, two different `ModuleId`s — even though their
/// `ModuleKey` is identical.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ModuleSite {
    parent: Option<ModuleId>,
    key: ModuleKey,
}

impl ModuleSite {
    #[must_use]
    pub(crate) const fn new(parent: Option<ModuleId>, key: ModuleKey) -> Self {
        Self { parent, key }
    }

    #[must_use]
    pub(crate) const fn parent(&self) -> Option<ModuleId> {
        self.parent
    }

    #[must_use]
    pub(crate) const fn key(&self) -> &ModuleKey {
        &self.key
    }
}

/// The box an embedder resolved for an embedded module's host, per axis.
///
/// `Some(px)` is a definite size the child fills: the host's resolved width,
/// or its height when the embedder's CSS set one. `None` means the child
/// measures that axis intrinsically. The embedder sizes the host from the
/// child's *intrinsic* report (see `ChildReport`), never from the size it was
/// laid out at under this constraint, so the two directions cannot feed back
/// into each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SizeConstraint {
    width: Option<u32>,
    height: Option<u32>,
}

impl SizeConstraint {
    /// No definite size on either axis, so the module measures both intrinsically; used until a
    /// parent has placed it.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            width: None,
            height: None,
        }
    }

    #[must_use]
    pub(crate) const fn new(width: Option<u32>, height: Option<u32>) -> Self {
        Self { width, height }
    }

    #[must_use]
    pub(crate) const fn width(&self) -> Option<u32> {
        self.width
    }

    #[must_use]
    pub(crate) const fn height(&self) -> Option<u32> {
        self.height
    }
}

/// A child's rect within its parent's tree, plus whatever size constraint the
/// parent's CSS placed on it. What a `LayoutSender` delivers to the child.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildBounds {
    rect: Rect,
    constraint: SizeConstraint,
}

impl ChildBounds {
    #[must_use]
    pub(crate) const fn new(rect: Rect, constraint: SizeConstraint) -> Self {
        Self { rect, constraint }
    }

    #[must_use]
    pub(crate) const fn rect(&self) -> Rect {
        self.rect
    }

    #[must_use]
    pub(crate) const fn constraint(&self) -> SizeConstraint {
        self.constraint
    }
}

/// Which tree a `ChildModuleLayout` was collected from — the bar's own
/// render tree, or one of the three floating kinds.
///
/// Kept dependency-free in `shared::primitives` rather than reusing
/// `vdom::domain::SurfaceSpace` directly, so this crate-wide vocabulary type
/// doesn't pull a `features::*` dependency into `shared::primitives`. A
/// child's `LayoutSurface` decides which physical Wayland surface its own
/// subsurface is parented to (`adapters::wayland::SurfaceParent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum LayoutSurface {
    #[default]
    Bar,
    Popup,
    Panel,
    Tooltip,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_is_bar() {
        assert_eq!(LayoutSurface::default(), LayoutSurface::Bar);
    }
}
