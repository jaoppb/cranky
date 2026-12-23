//! The registry port that loads, reloads and spawns module actors and resolves embedded modules to
//! them.
use super::dependencies::{ModuleRuntimeDependencies, ModuleSetup};
use super::errors::RegistryLoadError;
use super::layout::{LayoutEventSender, LayoutSender};
use async_trait::async_trait;
use cranky_config::domain::Config;
use cranky_events::signals::SignalKind;
use cranky_primitives::{ContentVariant, LayoutSurface, ModuleId, ModuleKey, ModuleOptions};
use cranky_render::layout_engine::domain::DisplayCommandSender;
use cranky_render::vdom::domain::UiCommandSender;

/// The `ModuleId` minted for a lazy spawn, plus the sender its new actor's
/// layout channel is reached through.
///
/// What `spawn_module` hands back instead of a bare `(ModuleId, Snd)` tuple,
/// whose two positions carry no names of their own at the call site.
/// What spawning a module hands back: its id and the sender of its layout bounds.
pub struct SpawnedModule<Snd: LayoutSender> {
    id: ModuleId,
    sender: Snd,
}

impl<Snd: LayoutSender> std::fmt::Debug for SpawnedModule<Snd> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SpawnedModule")
            .finish_non_exhaustive()
    }
}

impl<Snd: LayoutSender> SpawnedModule<Snd> {
    /// The result of spawning module `id`, whose layout bounds go through `sender`.
    #[must_use]
    pub const fn new(id: ModuleId, sender: Snd) -> Self {
        Self { id, sender }
    }

    /// The id of the spawned module.
    #[must_use]
    pub const fn id(&self) -> ModuleId {
        self.id
    }

    /// The sender of the spawned module's layout bounds.
    #[must_use]
    pub fn into_sender(self) -> Snd {
        self.sender
    }
}

/// A module actor whose task ended in a panic, with what the panic said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModulePanic {
    id: ModuleId,
    message: String,
}

impl ModulePanic {
    /// The report that the actor of module `id` panicked with `message`.
    #[must_use]
    pub const fn new(id: ModuleId, message: String) -> Self {
        Self { id, message }
    }

    /// The module whose actor panicked.
    #[must_use]
    pub const fn id(&self) -> ModuleId {
        self.id
    }

    /// What the panic said, or a note that it carried no text.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// A module some parent embeds with no actor of its own yet.
///
/// It holds the parent, the module's key, the options the embedding call passed and which of the
/// parent's surfaces it sits on, which a lazy spawn builds the new actor from.
#[derive(Debug, Clone, PartialEq)]
pub struct LazySite {
    parent: ModuleId,
    key: ModuleKey,
    options: ModuleOptions,
    surface: LayoutSurface,
}

impl LazySite {
    /// The site of `key` under `parent`, with no options, in the parent's bar tree.
    #[must_use]
    pub fn new(parent: ModuleId, key: ModuleKey) -> Self {
        Self {
            parent,
            key,
            options: ModuleOptions::default(),
            surface: LayoutSurface::Bar,
        }
    }

    /// This site with the options the embedding call passed.
    #[must_use]
    pub fn with_options(mut self, options: ModuleOptions) -> Self {
        self.options = options;
        self
    }

    /// This site on `surface`.
    #[must_use]
    pub const fn with_surface(mut self, surface: LayoutSurface) -> Self {
        self.surface = surface;
        self
    }

    /// The module that embeds the site.
    #[must_use]
    pub const fn parent(&self) -> ModuleId {
        self.parent
    }

    /// The key of the module the site embeds.
    #[must_use]
    pub const fn key(&self) -> &ModuleKey {
        &self.key
    }

    /// The tree the module sits in.
    #[must_use]
    pub const fn surface(&self) -> LayoutSurface {
        self.surface
    }

    /// The module's key and the options of the embedding call, for the spawn
    /// that builds the module from them.
    #[must_use]
    pub fn into_key_and_options(self) -> (ModuleKey, ModuleOptions) {
        (self.key, self.options)
    }
}

/// What the app drives the loaded modules through: loading, spawning, reloading and lazily
/// spawning them, and what they subscribe to.
#[async_trait]
pub trait ModuleRegistryPort<
    Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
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

    /// Spawns an actor for every loaded module and hands back the sender of each one's layout bounds.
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
        name: &cranky_primitives::ModuleName,
        setup: ModuleSetup<'_, Fact, LS, DS, US>,
    ) -> Result<std::collections::HashMap<ModuleId, Snd>, RegistryLoadError>;

    /// Loads and spawns the content variant `variant` of a bar, an actor for each of its
    /// modules, and hands back the sender of each one's layout bounds. Nothing of the variant
    /// stays loaded when one of its modules fails.
    ///
    /// # Errors
    ///
    /// Returns `RegistryLoadError` if a module of the variant can't be found or initialised.
    fn spawn_variant(
        &mut self,
        variant: &(cranky_primitives::BarName, ContentVariant),
        setup: ModuleSetup<'_, Fact, LS, DS, US>,
    ) -> Result<std::collections::HashMap<ModuleId, Snd>, RegistryLoadError>;

    /// Stops the content variant `variant` of a bar and forgets every module of it, the lazily
    /// embedded ones included. Returns their ids.
    fn drop_variant(
        &mut self,
        variant: &(cranky_primitives::BarName, ContentVariant),
    ) -> Vec<ModuleId>;

    /// The module each content variant of each bar itself runs as, by bar name and variant.
    fn root_modules(
        &self,
    ) -> &std::collections::BTreeMap<(cranky_primitives::BarName, ContentVariant), ModuleId>;
    /// The id of every loaded module.
    fn module_ids(&self) -> &[ModuleId];
    /// Derived on the fly from each site's `ModuleKey` — there is no
    /// durable `ModuleId -> ModuleName`-only store any more, so this
    /// allocates a fresh map per call.
    fn module_names(&self) -> std::collections::HashMap<ModuleId, cranky_primitives::ModuleName>;
    /// The ids loaded under `name`, with their instance ids.
    fn name_to_ids(
        &self,
    ) -> &std::collections::HashMap<cranky_primitives::ModuleName, Vec<ModuleId>>;

    /// This module's full `(name, instance_id)` — unlike `module_names`,
    /// distinguishes two sites of the same name from each other. Derived on
    /// the fly from each site's `ModuleKey`, for the same reason as
    /// `module_names`.
    fn module_keys(&self) -> std::collections::HashMap<ModuleId, cranky_primitives::ModuleKey>;

    /// Resolves the concrete actor embedded at `key` by `parent` — the
    /// per-site-aware replacement for guessing via `name_to_ids().first()`,
    /// which can't tell two parents' same-named children apart.
    fn resolve_site(
        &self,
        parent: Option<ModuleId>,
        key: &cranky_primitives::ModuleKey,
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

    /// The modules whose styles include the sheet `name`.
    fn modules_using_style(
        &self,
        sheet: &cranky_render::styling::domain::StyleSheetName,
    ) -> Vec<cranky_primitives::ModuleName>;

    /// The modules that asked for the library `name`.
    fn modules_using_library(&self, name: &str) -> Vec<cranky_primitives::ModuleName>;

    /// Forgets every loaded module.
    fn clear(&mut self);

    /// The channel the registry reports the actors that panicked on, handed out once: later
    /// calls return `None`. A task that ended normally, or was aborted, is never reported.
    fn take_panic_reports(&mut self) -> Option<tokio::sync::mpsc::UnboundedReceiver<ModulePanic>>;

    /// Registers the D-Bus subscriptions every loaded module asks for.
    async fn register_dbus_subscriptions(
        &self,
        dbus: &mut cranky_dbus::subscription_manager::DbusSubscriptionManager,
    );

    /// The signals some loaded module subscribes to.
    fn active_signal_subscriptions(&self) -> &std::collections::HashSet<SignalKind>;
}
