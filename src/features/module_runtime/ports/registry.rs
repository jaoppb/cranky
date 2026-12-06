//! The registry port that loads, reloads and spawns module actors and resolves embedded modules to
//! them.
use super::dependencies::{ModuleRuntimeDependencies, ModuleSetup};
use super::errors::RegistryLoadError;
use super::layout::{LayoutEventSender, LayoutSender};
use crate::features::render::layout_engine::domain::DisplayCommandSender;
use crate::features::render::vdom::domain::UiCommandSender;
use crate::shared::config::domain::Config;
use crate::shared::events::signals::SignalKind;
use crate::shared::primitives::{LayoutSurface, ModuleId, ModuleKey, ModuleOptions};
use async_trait::async_trait;

/// The `ModuleId` minted for a lazy spawn, plus the sender its new actor's
/// layout channel is reached through.
///
/// What `spawn_module` hands back instead of a bare `(ModuleId, Snd)` tuple,
/// whose two positions carry no names of their own at the call site.
pub(crate) struct SpawnedModule<Snd: LayoutSender> {
    id: ModuleId,
    sender: Snd,
}

impl<Snd: LayoutSender> SpawnedModule<Snd> {
    #[must_use]
    pub(crate) const fn new(id: ModuleId, sender: Snd) -> Self {
        Self { id, sender }
    }

    #[must_use]
    pub(crate) const fn id(&self) -> ModuleId {
        self.id
    }

    #[must_use]
    pub(crate) fn into_sender(self) -> Snd {
        self.sender
    }
}

/// A module some parent embeds with no actor of its own yet: the parent, the module's key, the
/// options the embedding call passed and which of the parent's surfaces it sits on, which a lazy
/// spawn builds the new actor from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LazySite {
    parent: ModuleId,
    key: ModuleKey,
    options: ModuleOptions,
    surface: LayoutSurface,
}

impl LazySite {
    /// The site of `key` under `parent`, with no options, in the parent's bar tree.
    #[must_use]
    pub(crate) fn new(parent: ModuleId, key: ModuleKey) -> Self {
        Self {
            parent,
            key,
            options: ModuleOptions::default(),
            surface: LayoutSurface::Bar,
        }
    }

    #[must_use]
    pub(crate) fn with_options(mut self, options: ModuleOptions) -> Self {
        self.options = options;
        self
    }

    #[must_use]
    pub(crate) const fn with_surface(mut self, surface: LayoutSurface) -> Self {
        self.surface = surface;
        self
    }

    #[must_use]
    pub(crate) const fn parent(&self) -> ModuleId {
        self.parent
    }

    #[must_use]
    pub(crate) const fn key(&self) -> &ModuleKey {
        &self.key
    }

    #[must_use]
    pub(crate) const fn surface(&self) -> LayoutSurface {
        self.surface
    }

    /// The module's key and the options of the embedding call, for the spawn
    /// that builds the module from them.
    #[must_use]
    pub(crate) fn into_key_and_options(self) -> (ModuleKey, ModuleOptions) {
        (self.key, self.options)
    }
}

#[async_trait]
pub(crate) trait ModuleRegistryPort<
    Fact: crate::shared::canvas::ports::canvas::CanvasFactory + 'static,
    LS: LayoutEventSender + 'static,
    DS: DisplayCommandSender + 'static,
    US: UiCommandSender + 'static,
    Snd: LayoutSender + 'static,
>: Send + Sync
{
    /// Load module configurations into registry.
    ///
    /// # Errors
    ///
    /// Returns `RegistryLoadError` if module loading fails.
    fn load(&mut self, config: &Config) -> Result<(), RegistryLoadError>;

    fn spawn_all(
        &mut self,
        deps: &ModuleRuntimeDependencies<Fact, LS, DS, US>,
    ) -> std::collections::HashMap<ModuleId, Snd>;

    /// Reload a specific module by name.
    ///
    /// # Errors
    ///
    /// Returns `RegistryLoadError` if module reload fails.
    fn reload_module(
        &mut self,
        name: &crate::shared::primitives::ModuleName,
        setup: ModuleSetup<'_, Fact, LS, DS, US>,
    ) -> Result<std::collections::HashMap<ModuleId, Snd>, RegistryLoadError>;

    fn root_module(&self) -> Option<ModuleId>;
    fn module_ids(&self) -> &[ModuleId];
    /// Derived on the fly from each site's `ModuleKey` — there is no
    /// durable `ModuleId -> ModuleName`-only store any more, so this
    /// allocates a fresh map per call.
    fn module_names(
        &self,
    ) -> std::collections::HashMap<ModuleId, crate::shared::primitives::ModuleName>;
    fn name_to_ids(
        &self,
    ) -> &std::collections::HashMap<crate::shared::primitives::ModuleName, Vec<ModuleId>>;

    /// This module's full `(name, instance_id)` — unlike `module_names`,
    /// distinguishes two sites of the same name from each other. Derived on
    /// the fly from each site's `ModuleKey`, for the same reason as
    /// `module_names`.
    fn module_keys(
        &self,
    ) -> std::collections::HashMap<ModuleId, crate::shared::primitives::ModuleKey>;

    /// Resolves the concrete actor embedded at `key` by `parent` — the
    /// per-site-aware replacement for guessing via `name_to_ids().first()`,
    /// which can't tell two parents' same-named children apart.
    fn resolve_site(
        &self,
        parent: Option<ModuleId>,
        key: &crate::shared::primitives::ModuleKey,
    ) -> Option<ModuleId>;

    /// The real parent this site was loaded or spawned under — `None` for
    /// the root and for an unknown id. Lets a caller walk the ancestor chain
    /// (cycle detection) without reaching into the registry's own maps.
    fn parent_of(&self, id: ModuleId) -> Option<ModuleId>;

    /// Mints a `ModuleId` for a `Module` node with no existing actor and
    /// spawns it immediately, instead of waiting for the next `spawn_all`.
    /// Used for lazy discovery: rendering `ui.module(name)` with no site
    /// resolves to no actor, which is the caller's cue to spawn one here.
    ///
    /// # Errors
    ///
    /// Returns `RegistryLoadError` if the named module can't be found or its
    /// `init()` fails — the caller decides what a failed lazy spawn means
    /// (an error placeholder), unlike `load()`, where the same failure is
    /// fatal at boot.
    fn spawn_module(
        &mut self,
        site: LazySite,
        setup: ModuleSetup<'_, Fact, LS, DS, US>,
    ) -> Result<SpawnedModule<Snd>, RegistryLoadError>;

    fn modules_using_style(
        &self,
        sheet: &crate::features::render::styling::domain::StyleSheetName,
    ) -> Vec<crate::shared::primitives::ModuleName>;

    fn clear(&mut self);

    async fn register_dbus_subscriptions(
        &self,
        dbus: &mut crate::shared::dbus::subscription_manager::DbusSubscriptionManager,
    );

    fn active_signal_subscriptions(&self) -> &std::collections::HashSet<SignalKind>;
}
