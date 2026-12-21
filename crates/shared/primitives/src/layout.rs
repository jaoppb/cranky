//! Vocabulary the layout engine, the registry and the Wayland adapter share for embedding child
//! modules and sizing them.
//!
//! It holds the layout descriptors and size reports of child modules, their keys and embedding
//! sites, the bounds an embedder resolves, and the surface a module is laid out on.
use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::bar::BarName;
use super::geometry::{Rect, Size};
use super::ids::{ModuleId, ModuleInstanceId, ModuleName};
use super::options::ModuleOptions;
use super::variant::ContentVariant;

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
    pub fn new(key: ModuleKey, bounds: ChildBounds, surface: LayoutSurface) -> Self {
        Self {
            key,
            bounds,
            options: ModuleOptions::default(),
            surface,
        }
    }

    /// This layout with the options the embedding `ui.module(name, { ... })` call passed.
    #[must_use]
    pub fn with_options(mut self, options: ModuleOptions) -> Self {
        self.options = options;
        self
    }

    /// The key that tells this child from the other modules embedded in the same tree.
    #[must_use]
    pub const fn key(&self) -> &ModuleKey {
        &self.key
    }

    /// The rect this child occupies in its parent's tree and the size constraint the parent's
    /// CSS placed on it.
    #[must_use]
    pub const fn bounds(&self) -> ChildBounds {
        self.bounds
    }

    /// The options the embedding `ui.module` call passed.
    #[must_use]
    pub const fn options(&self) -> &ModuleOptions {
        &self.options
    }

    /// The render tree this child was embedded in.
    #[must_use]
    pub const fn surface(&self) -> LayoutSurface {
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
pub struct ChildReport {
    size: Size,
    settled_width: Option<u32>,
}

impl ChildReport {
    /// Pairs the size a child reported with the width it settled on, when it settled one.
    #[must_use]
    pub const fn new(size: Size, settled_width: Option<u32>) -> Self {
        Self {
            size,
            settled_width,
        }
    }

    /// The size the child reported.
    #[must_use]
    pub const fn size(&self) -> &Size {
        &self.size
    }

    /// The width the child settled on, or `None` when it has not settled one.
    #[must_use]
    pub const fn settled_width(&self) -> Option<u32> {
        self.settled_width
    }
}

/// Strongly-typed map of child module reports per monitor
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChildSizesMap(HashMap<ModuleKey, ChildReport>);

impl ChildSizesMap {
    /// An empty map: no child has reported a size yet.
    #[must_use]
    pub fn new() -> Self {
        Self(HashMap::new())
    }

    /// Records `size` as the report of `key`, with no settled width.
    pub fn insert(&mut self, key: ModuleKey, size: Size) {
        self.insert_report(key, ChildReport::new(size, None));
    }

    /// Records the report a child sent for `key`, replacing the previous one.
    pub fn insert_report(&mut self, key: ModuleKey, report: ChildReport) {
        self.0.insert(key, report);
    }

    /// Forgets the reports of every module of `variant` of `bar`; true when there were any.
    pub fn forget_variant(&mut self, bar: &BarName, variant: &ContentVariant) -> bool {
        let before = self.0.len();
        self.0
            .retain(|key, _| key.bar() != bar || key.variant() != variant);
        self.0.len() != before
    }

    /// The size `key` last reported, falling back to the report of the same module's
    /// instance-less key in the same bar.
    #[must_use]
    pub fn get_by_key_or_bare(&self, key: &ModuleKey) -> Option<&Size> {
        self.report_by_key_or_bare(key).map(ChildReport::size)
    }

    /// The full report `key` last sent, falling back to the report of the same module's
    /// instance-less key in the same bar.
    #[must_use]
    pub fn report_by_key_or_bare(&self, key: &ModuleKey) -> Option<&ChildReport> {
        self.0.get(key).or_else(|| {
            key.instance_id()?;
            self.0.get(&key.without_instance())
        })
    }
}

/// Strongly-typed key identifying a module invocation (bar, content variant, name and optional
/// instance ID)
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModuleKey {
    bar: BarName,
    variant: ContentVariant,
    name: ModuleName,
    instance_id: Option<ModuleInstanceId>,
}

impl ModuleKey {
    /// Names a module of `bar`, and optionally the instance of it that is embedded.
    #[must_use]
    pub const fn new(
        bar: BarName,
        name: ModuleName,
        instance_id: Option<ModuleInstanceId>,
    ) -> Self {
        Self {
            bar,
            variant: ContentVariant::none(),
            name,
            instance_id,
        }
    }

    /// This key in the content variant `variant` of its bar.
    #[must_use]
    pub fn in_variant(mut self, variant: ContentVariant) -> Self {
        self.variant = variant;
        self
    }

    /// This key without its instance: the module's only instance in the same bar and variant.
    #[must_use]
    pub fn without_instance(&self) -> Self {
        Self {
            instance_id: None,
            ..self.clone()
        }
    }

    /// The key of a module's only instance in `bar`, named `name`.
    #[must_use]
    pub fn from_name(bar: BarName, name: impl Into<ModuleName>) -> Self {
        Self {
            bar,
            variant: ContentVariant::default(),
            name: name.into(),
            instance_id: None,
        }
    }

    /// The bar the module instance belongs to.
    #[must_use]
    pub const fn bar(&self) -> &BarName {
        &self.bar
    }

    /// The content variant of the bar the module instance belongs to.
    #[must_use]
    pub const fn variant(&self) -> &ContentVariant {
        &self.variant
    }

    /// The name of the module's script.
    #[must_use]
    pub const fn name(&self) -> &ModuleName {
        &self.name
    }

    /// Which instance of the module this is, or `None` for the only one.
    #[must_use]
    pub const fn instance_id(&self) -> Option<&ModuleInstanceId> {
        self.instance_id.as_ref()
    }
}

impl fmt::Display for ModuleKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(id) = &self.instance_id {
            write!(f, "{}{}/{}:{id}", self.bar, self.variant, self.name)
        } else {
            write!(f, "{}{}/{}", self.bar, self.variant, self.name)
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
pub struct ModuleSite {
    parent: Option<ModuleId>,
    key: ModuleKey,
}

impl ModuleSite {
    /// Tells a module site: the module that embeds the child, and the child's key.
    #[must_use]
    pub const fn new(parent: Option<ModuleId>, key: ModuleKey) -> Self {
        Self { parent, key }
    }

    /// The module that embeds the child, or `None` for the bar itself.
    #[must_use]
    pub const fn parent(&self) -> Option<ModuleId> {
        self.parent
    }

    /// The key of the child embedded at this site.
    #[must_use]
    pub const fn key(&self) -> &ModuleKey {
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

    /// Constrains the width and height of a child, each when it has a limit.
    #[must_use]
    pub const fn new(width: Option<u32>, height: Option<u32>) -> Self {
        Self { width, height }
    }

    /// The width the CSS limits the child to, or `None` when it does not.
    #[must_use]
    pub const fn width(&self) -> Option<u32> {
        self.width
    }

    /// The height the CSS limits the child to, or `None` when it does not.
    #[must_use]
    pub const fn height(&self) -> Option<u32> {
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
    /// Places a child at `rect` with the constraint its parent's CSS put on it.
    #[must_use]
    pub const fn new(rect: Rect, constraint: SizeConstraint) -> Self {
        Self { rect, constraint }
    }

    /// The rect the child occupies in its parent's tree.
    #[must_use]
    pub const fn rect(&self) -> Rect {
        self.rect
    }

    /// The size constraint the parent's CSS placed on the child.
    #[must_use]
    pub const fn constraint(&self) -> SizeConstraint {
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
pub enum LayoutSurface {
    /// The bar's own render tree.
    #[default]
    Bar,
    /// A popup's render tree.
    Popup,
    /// A panel's render tree.
    Panel,
    /// A tooltip's render tree.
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
