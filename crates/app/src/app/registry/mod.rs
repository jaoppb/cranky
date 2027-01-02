use cranky_config::domain::{ModuleConfig, VariantOutputs};
use cranky_images::domain::limits::{ImageLimits, SharedLimits};

use cranky_module_runtime::domain::stats::{Stage, StageGuard, StatsKey};
use cranky_module_runtime::ports::{AnyModulePort, LibraryRecord, ModuleRegistryPort};

use cranky_module_runtime::ports::{BarView, InitContext};
use cranky_primitives::{BarName, ContentVariant, ModuleId, ModuleOptions};
use std::collections::HashMap;
use std::sync::Arc;

use crate::app::builtins;

mod bars;
mod deprecations;
mod fonts;
mod live_styles;
mod variants;
mod watch;
use bars::BarScope;
pub(in crate::app) use bars::bar_modules;
use cranky_config::ports::FontValidatorPort;
use deprecations::DeprecationWarnings;
use fonts::FontWarnings;
use live_styles::{LiveStyles, SheetLoading};

use cranky_render::styling::domain::StyleSheetName;
use cranky_render::styling::ports::StyleResolverPort;
use std::collections::HashSet;

/// One module site's durable facts: its full key (name + instance), the
/// parent it's embedded under, and the `LayoutSurface` it was spawned onto.
///
/// Replaces the old `module_names` + `module_keys` + `module_parents` trio
/// of parallel per-`ModuleId` maps, which every write site had to keep in
/// lockstep by hand, and which had no durable place to remember a lazily
/// spawned site's `LayoutSurface` — so a reload of an embedded module (see
/// `reload_module`) silently reset it back to `LayoutSurface::Bar`.
#[derive(Debug, Clone)]
struct ModuleSiteInfo {
    key: cranky_primitives::ModuleKey,
    parent: Option<ModuleId>,
    surface: cranky_primitives::LayoutSurface,
    /// The outputs the site's bar variant runs on.
    monitors: VariantOutputs,
}

impl ModuleSiteInfo {
    /// The site of a module of the bar `scope` loads, which the configuration declares: keyed by
    /// its name alone in the scope's variant, in its parent's bar tree, on the outputs of that
    /// variant.
    fn configured(
        scope: &BarScope<'_>,
        name: cranky_primitives::ModuleName,
        parent: Option<ModuleId>,
    ) -> Self {
        let bar = scope.bar();
        let key = cranky_primitives::ModuleKey::from_name(bar.name().clone(), name)
            .in_variant(scope.variant().clone());
        Self {
            key,
            parent,
            surface: cranky_primitives::LayoutSurface::Bar,
            monitors: bar.outputs_of(scope.variant()),
        }
    }

    #[must_use]
    const fn parent(&self) -> Option<ModuleId> {
        self.parent
    }
}

/// A module the registry has loaded and initialised, with the id its site
/// was given, ready for `spawn_site_actor` to run.
struct LoadedModule {
    id: ModuleId,
    module: Box<dyn AnyModulePort>,
}

/// The channel on which the module actors report a panic.
type PanicChannel = (
    tokio::sync::mpsc::UnboundedSender<cranky_module_runtime::ports::ModulePanic>,
    tokio::sync::mpsc::UnboundedReceiver<cranky_module_runtime::ports::ModulePanic>,
);

pub(super) struct ModuleRegistry {
    /// Where the scripts keep what they save with `sys.store`.
    store: std::sync::Arc<dyn cranky_store::ports::Store>,
    modules: HashMap<ModuleId, Box<dyn AnyModulePort>>,
    module_configs: HashMap<ModuleId, ModuleConfig>,
    /// The root of every content variant of every bar, by bar name and variant.
    root_modules: std::collections::BTreeMap<(BarName, ContentVariant), ModuleId>,
    module_ids: Vec<ModuleId>,
    name_to_ids: HashMap<cranky_primitives::ModuleName, Vec<ModuleId>>,
    /// Every module site's durable facts, keyed by its `ModuleId`. The
    /// single source of truth for a site's key, parent and surface across
    /// its whole lifetime — see `ModuleSiteInfo`.
    sites: HashMap<ModuleId, ModuleSiteInfo>,
    /// `(parent, key) -> id`, so a `ContainerLayoutsCalculated` event naming
    /// its own parent and a child's key resolves to the one actor embedded
    /// at that exact site, not just any actor sharing that name.
    site_index: HashMap<cranky_primitives::ModuleSite, ModuleId>,
    /// Monotonic, never reused for the registry's lifetime — unlike the old
    /// per-`load()` local counter, this survives a single lazy spawn between
    /// full config reloads, so a lazily-minted `ModuleId` can never collide
    /// with a config-declared one.
    next_module_id: u32,
    /// Every actor `spawn_module_lazy` and `spawn_variant` have handed off to their own task,
    /// keyed by its `ModuleId`. Unlike a config-declared module's actor
    /// (spawned via `spawn_all`/`reload_module`, which live for the whole
    /// registry generation they belong to), such an actor has no
    /// other owner — nothing else calls `clear()`'s `abort()` on it — so
    /// without this it would keep running forever past a config hot-reload
    /// or the end of its variant, orphaned and able to collide with a freshly
    /// re-minted `ModuleId` once `next_module_id` resets.
    actor_handles: HashMap<ModuleId, tokio::task::AbortHandle>,
    /// Where the watcher of every actor task reports a panic.
    panic_tx: tokio::sync::mpsc::UnboundedSender<cranky_module_runtime::ports::ModulePanic>,
    /// The other end of `panic_tx`, until `take_panic_reports` hands it out.
    panic_rx:
        Option<tokio::sync::mpsc::UnboundedReceiver<cranky_module_runtime::ports::ModulePanic>>,
    dbus_subscriptions: Vec<cranky_dbus::domain::DBusSubscription>,
    style_to_modules: HashMap<StyleSheetName, HashSet<cranky_primitives::ModuleName>>,
    /// The live record of the libraries each loaded module asks for.
    library_records: HashMap<ModuleId, cranky_module_runtime::ports::LibraryRecord>,
    /// The signals each loaded module subscribes to, so a reload that drops one can recompute
    /// `active_signals` instead of only ever adding to it.
    signal_subscriptions: HashMap<ModuleId, Vec<cranky_events::signals::SignalKind>>,
    /// Every signal some loaded module subscribes to, recomputed from `signal_subscriptions`.
    active_signals: HashSet<cranky_events::signals::SignalKind>,
    app_env: std::sync::Arc<cranky_env::domain::AppEnvironment>,
    /// The pictures the modules' `ui.image` sources name, shared by every module's renders.
    images: Arc<dyn cranky_images::ports::ImageStorePort>,
    /// Where the `[images]` limits of the configuration are put in force.
    image_limits: SharedLimits,
    /// The stats of every module, which a failed `init` is counted in: that module has no task to
    /// count it.
    stats: Arc<cranky_module_runtime::domain::stats::StatsTable>,
    /// Reports the fonts the loaded sheets name that are not installed; `None` reports nothing.
    font_warnings: Option<Arc<FontWarnings>>,
    /// Says which modules use names a later release stops reading.
    deprecations: DeprecationWarnings,
}

impl ModuleRegistry {
    /// This registry, counting the modules whose `init` fails into `stats` instead of a table of
    /// its own.
    #[must_use]
    pub(crate) fn with_stats(
        mut self,
        stats: Arc<cranky_module_runtime::domain::stats::StatsTable>,
    ) -> Self {
        self.stats = stats;
        self
    }

    /// This registry, whose modules save with `sys.store` in `store` instead of in memory.
    #[must_use]
    pub(crate) fn with_store(mut self, store: Arc<dyn cranky_store::ports::Store>) -> Self {
        self.store = store;
        self
    }

    /// This registry, with its modules reading the pictures of `ui.image` sources from `images`
    /// instead of an empty store.
    #[must_use]
    pub(crate) fn with_images(
        mut self,
        images: Arc<dyn cranky_images::ports::ImageStorePort>,
    ) -> Self {
        self.images = images;
        self
    }

    /// This registry, putting the `[images]` limits it loads in force in `limits` instead of for
    /// the whole process.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_image_limits(mut self, limits: SharedLimits) -> Self {
        self.image_limits = limits;
        self
    }

    /// This registry, warning once about each font a loaded sheet names that `validator` does
    /// not find.
    #[must_use]
    pub(crate) fn with_font_validator(
        mut self,
        validator: impl FontValidatorPort + 'static,
    ) -> Self {
        self.font_warnings = Some(Arc::new(FontWarnings::new(Box::new(validator))));
        self
    }

    #[must_use]
    pub(crate) fn new(app_env: std::sync::Arc<cranky_env::domain::AppEnvironment>) -> Self {
        Self::reporting_to(app_env, tokio::sync::mpsc::unbounded_channel())
    }

    /// An empty registry whose actors report their panics on `panic_tx`, heard on `panic_rx`.
    fn reporting_to(
        app_env: std::sync::Arc<cranky_env::domain::AppEnvironment>,
        (panic_tx, panic_rx): PanicChannel,
    ) -> Self {
        Self {
            store: std::sync::Arc::new(cranky_store::adapters::MemoryStore::default()),
            modules: HashMap::new(),
            module_configs: HashMap::new(),
            root_modules: std::collections::BTreeMap::new(),
            module_ids: Vec::new(),
            name_to_ids: HashMap::new(),
            sites: HashMap::new(),
            site_index: HashMap::new(),
            next_module_id: 0,
            actor_handles: HashMap::new(),
            panic_tx,
            panic_rx: Some(panic_rx),
            dbus_subscriptions: Vec::new(),
            style_to_modules: HashMap::new(),
            library_records: HashMap::new(),
            signal_subscriptions: HashMap::new(),
            active_signals: HashSet::new(),
            app_env,
            images: Arc::new(cranky_images::ports::NoImages::new()),
            image_limits: SharedLimits::process(),
            stats: Arc::default(),
            font_warnings: None,
            deprecations: DeprecationWarnings::default(),
        }
    }

    pub(crate) fn clear(&mut self) {
        // Every lazily spawned actor is orphaned the instant the registry
        // it belongs to is cleared — nothing else will ever abort it, and
        // `next_module_id` resetting below means its old id can be handed
        // to a brand-new actor. Abort first, so that reuse never races a
        // still-running orphan.
        for (_, handle) in self.actor_handles.drain() {
            handle.abort();
        }

        self.modules.clear();
        self.module_configs.clear();
        self.root_modules.clear();
        self.module_ids.clear();
        self.name_to_ids.clear();
        self.sites.clear();
        self.site_index.clear();
        self.next_module_id = 0;
        self.dbus_subscriptions.clear();
        self.style_to_modules.clear();
        self.library_records.clear();
        self.signal_subscriptions.clear();
        self.active_signals.clear();
    }

    #[must_use]
    pub(crate) fn modules_using_style(
        &self,
        sheet: &StyleSheetName,
    ) -> Vec<cranky_primitives::ModuleName> {
        let mut users: HashSet<cranky_primitives::ModuleName> = self
            .style_to_modules
            .get(sheet)
            .cloned()
            .unwrap_or_default();
        users.extend(self.modules_brought(sheet));
        users.into_iter().collect()
    }

    /// The modules whose libraries declare `sheet`, including one loaded after `init`.
    fn modules_brought(
        &self,
        sheet: &StyleSheetName,
    ) -> impl Iterator<Item = cranky_primitives::ModuleName> {
        self.library_records
            .iter()
            .filter(|(_, record)| record.declares(sheet))
            .filter_map(|(id, _)| self.module_configs.get(id))
            .map(|config| config.name().clone())
    }

    #[must_use]
    pub(crate) fn modules_using_library(&self, name: &str) -> Vec<cranky_primitives::ModuleName> {
        let users: HashSet<cranky_primitives::ModuleName> = self
            .library_records
            .iter()
            .filter(|(_, record)| record.contains(name))
            .filter_map(|(id, _)| self.module_configs.get(id))
            .map(|config| config.name().clone())
            .collect();
        users.into_iter().collect()
    }

    /// The resolver of a module whose own list is `styles` and whose libraries fill `record`.
    #[must_use]
    pub(crate) fn create_style_resolver_for_module(
        &self,
        styles: &[StyleSheetName],
        record: LibraryRecord,
    ) -> std::sync::Arc<dyn StyleResolverPort> {
        let loading = SheetLoading::new(Arc::clone(&self.app_env), self.font_warnings.clone());
        std::sync::Arc::new(LiveStyles::new((styles, record), loading))
    }

    /// Mints an id for the module `config` names, finds and initialises it,
    /// and registers its subscriptions, styles and configuration. Where it
    /// sits is recorded apart, by `record_site`.
    fn load_single_module(
        &mut self,
        config: &ModuleConfig,
        home: (&cranky_config::domain::Config, &BarName),
    ) -> Result<LoadedModule, cranky_module_runtime::ports::RegistryLoadError> {
        let id = self.mint_module_id();
        let module = self.instantiate_module(config, home)?;

        self.record_dbus_subscriptions(module.as_ref());
        self.record_signal_subscriptions(id, module.as_ref());

        let mod_styles = module.styles();
        log_style_dependencies(config, id, mod_styles);
        self.record_style_dependencies(config.name(), mod_styles);
        self.library_records.insert(id, module.library_record());

        self.module_configs.insert(id, config.clone());
        self.name_to_ids
            .entry(config.name().clone())
            .or_default()
            .push(id);

        Ok(LoadedModule { id, module })
    }

    /// Hands out the next `ModuleId`, never reused for the registry's
    /// lifetime (until `clear`).
    const fn mint_module_id(&mut self) -> ModuleId {
        let id = ModuleId::new(self.next_module_id);
        self.next_module_id = self.next_module_id.saturating_add(1);
        id
    }

    /// Finds the script `config` names, for its engine, and initialises it
    /// with `config` and the full configuration.
    fn instantiate_module(
        &self,
        config: &ModuleConfig,
        home: (&cranky_config::domain::Config, &BarName),
    ) -> Result<Box<dyn AnyModulePort>, cranky_module_runtime::ports::RegistryLoadError> {
        let mut module = builtins::BuiltinModules::find_module_resolved(
            config.name(),
            config.engine(),
            (&self.app_env, home.0.resolution(), self.store.clone()),
        )
        .map_err(registry_load_error)?;

        let (full_config, bar) = home;
        let bar_view = BarView::in_config(full_config, bar);
        let stage = self.init_stage(bar, config);
        let initialised = module.init(config, &InitContext::new(full_config, &bar_view));
        drop(stage);
        initialised.map_err(|error| {
            self.record_init_failure(bar, config);
            cranky_module_runtime::ports::RegistryLoadError::ModuleInit {
                module_name: config.name().clone(),
                source: error,
            }
        })?;
        self.deprecations.check(module.as_ref(), config);
        Ok(module)
    }

    /// Marks the module `config` names in `bar` as in its `init` until the guard is dropped.
    fn init_stage(&self, bar: &BarName, config: &ModuleConfig) -> StageGuard {
        let key = cranky_primitives::ModuleKey::new(bar.clone(), config.name().clone(), None);
        self.stats.entry(&StatsKey::from(&key)).enter(Stage::Init)
    }

    /// Counts one failed `init` of the module `config` names in `bar`, in the entry that module
    /// has, which a failed load makes.
    fn record_init_failure(&self, bar: &BarName, config: &ModuleConfig) {
        let key = cranky_primitives::ModuleKey::new(bar.clone(), config.name().clone(), None);
        self.stats
            .entry(&cranky_module_runtime::domain::stats::StatsKey::from(&key))
            .record_script_error(cranky_module_runtime::domain::ScriptErrorKind::Init);
    }

    /// Adds the D-Bus subscriptions `module` declares to the ones the
    /// registry registers.
    fn record_dbus_subscriptions(&mut self, module: &dyn AnyModulePort) {
        for sub in module.dbus_subscriptions() {
            self.dbus_subscriptions.push(sub.clone());
        }
    }

    /// Records the signals `module`, loaded as `id`, subscribes to, replacing what an earlier
    /// module under `id` subscribed to, and recomputes the active signals from every module.
    fn record_signal_subscriptions(&mut self, id: ModuleId, module: &dyn AnyModulePort) {
        self.signal_subscriptions
            .insert(id, module.subscriptions().to_vec());
        self.recompute_active_signals();
    }

    /// Recomputes the active signals from what every loaded module subscribes to.
    fn recompute_active_signals(&mut self) {
        self.active_signals = self
            .signal_subscriptions
            .values()
            .flatten()
            .copied()
            .collect();
    }

    /// Lists the module `name` among the users of each sheet in `styles`.
    fn record_style_dependencies(
        &mut self,
        name: &cranky_primitives::ModuleName,
        styles: &[StyleSheetName],
    ) {
        for style_name in styles {
            self.style_to_modules
                .entry(style_name.clone())
                .or_default()
                .insert(name.clone());
        }
    }

    /// Records where the module `id` sits, and lists it among the modules
    /// of the registry.
    fn record_site(&mut self, id: ModuleId, site: ModuleSiteInfo) {
        self.site_index.insert(
            cranky_primitives::ModuleSite::new(site.parent, site.key.clone()),
            id,
        );
        self.sites.insert(id, site);
        self.module_ids.push(id);
    }

    /// Mints a `ModuleId` for a site with no config stanza — a `Module` node
    /// resolved lazily instead of declared under `[modules.*]` or
    /// `root.{left,center,right}` — and spawns its actor immediately rather
    /// than waiting for the next `spawn_all`. `find_module`/`init` failure is
    /// returned to the caller instead of being fatal: unlike `load()`, a
    /// lazy spawn happens mid-session, in the middle of some other module's
    /// render, and must not bring the bar down.
    fn spawn_module_lazy<
        Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
        LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
        DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
        US: cranky_render::vdom::domain::UiCommandSender + 'static,
    >(
        &mut self,
        site: cranky_module_runtime::ports::LazySite,
        setup: &cranky_module_runtime::ports::ModuleSetup<'_, Fact, LS, DS, US>,
    ) -> Result<
        cranky_module_runtime::ports::SpawnedModule<WatchLayoutSender>,
        cranky_module_runtime::ports::RegistryLoadError,
    > {
        let (parent, surface) = (site.parent(), site.surface());
        let monitors = self.sites.get(&parent).map_or_else(
            || VariantOutputs::of_bar(None),
            |info| info.monitors.clone(),
        );
        let (key, options) = site.into_key_and_options();
        let cfg = lazy_module_config(setup.config(), &key, &options);
        let loaded = self.load_single_module(&cfg, (setup.config(), key.bar()))?;
        let (id, parent) = (loaded.id, Some(parent));
        self.record_site(
            id,
            ModuleSiteInfo {
                key,
                parent,
                surface,
                monitors,
            },
        );

        let (sender, handle) = self.spawn_site_actor(loaded, setup.deps());
        self.actor_handles.insert(id, handle);

        Ok(cranky_module_runtime::ports::SpawnedModule::new(id, sender))
    }

    /// Spawns the actor that runs the loaded module `id` at its recorded
    /// site (see `build_site_context`), rendering with a style resolver
    /// built from the sheets the module declares. Returns the sender its
    /// layout goes through and the actor's task.
    fn spawn_site_actor<
        Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
        LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
        DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
        US: cranky_render::vdom::domain::UiCommandSender + 'static,
    >(
        &self,
        LoadedModule { id, module }: LoadedModule,
        deps: &cranky_module_runtime::ports::ModuleRuntimeDependencies<Fact, LS, DS, US>,
    ) -> (WatchLayoutSender, tokio::task::AbortHandle) {
        let (ctx, sender) = self.build_site_context(id, deps);

        let style_resolver =
            self.create_style_resolver_for_module(module.styles(), module.library_record());
        let vdom_diff = Arc::new(cranky_render::vdom::adapters::DefaultVdomDiffAdapter::new());

        let task = cranky_module_runtime::application::ModuleActor::new(
            module,
            ctx,
            cranky_module_runtime::domain::RenderServices::new(
                deps.canvas_factory().clone(),
                style_resolver,
                vdom_diff,
            )
            .with_images(self.images.clone()),
        )
        .spawn();
        (sender, watch::watch(id, task, self.panic_tx.clone()))
    }

    /// Builds the `ModuleContext` for an existing site's actor from its
    /// durable `ModuleSiteInfo` (`parent` + `surface`) rather than
    /// reconstructing it from scratch — shared by `spawn_all` and
    /// `reload_module` so a hot-reload of a module embedded via
    /// `ui.module()` inside an open popup/panel/tooltip rebuilds onto the
    /// same `LayoutSurface` it was originally spawned on, instead of
    /// silently resetting to `LayoutSurface::Bar` (`ModuleContext::new`'s
    /// default). An id with no recorded site falls back to `Bar` /
    /// no-parent, which only ever happens for a root module during initial
    /// `load()`, before `spawn_all` has a chance to run.
    ///
    /// The context reads its layout from a new channel, whose sender comes
    /// back with it for whoever lays the module out.
    fn build_site_context<
        Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
        LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
        DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
        US: cranky_render::vdom::domain::UiCommandSender + 'static,
    >(
        &self,
        id: ModuleId,
        deps: &cranky_module_runtime::ports::ModuleRuntimeDependencies<Fact, LS, DS, US>,
    ) -> (
        cranky_module_runtime::application::ModuleContext<LS, DS, US>,
        WatchLayoutSender,
    ) {
        let (sender, layout_rx, requests_rx) = WatchLayoutSender::channels();
        let site = self.sites.get(&id);
        let parent_id = site.and_then(ModuleSiteInfo::parent);
        let surface = site.map_or(cranky_primitives::LayoutSurface::Bar, |site_info| {
            site_info.surface
        });

        let bar = site.map_or_else(BarName::main, |site_info| site_info.key.bar().clone());
        let monitors = site.map_or_else(
            || VariantOutputs::of_bar(None),
            |site_info| site_info.monitors.clone(),
        );

        let ctx = cranky_module_runtime::application::ModuleContext::new(
            id,
            deps.handles().clone(),
            layout_rx,
        )
        .with_parent(parent_id)
        .with_surface(surface)
        .with_bar(bar)
        .with_monitors(monitors)
        .with_requests(requests_rx);
        (keyed(ctx, site), sender)
    }

    /// Loads `scope`'s bar: its root, then the modules it places, as the sites of that bar.
    fn load_bar(
        &mut self,
        scope: &BarScope<'_>,
    ) -> Result<(), cranky_module_runtime::ports::RegistryLoadError> {
        let (root, children) = scope.modules();
        let root_id = self.load_root(scope, &root)?;
        for child in &children {
            let LoadedModule { id, module } =
                self.load_single_module(child, (scope.config(), scope.bar().name()))?;
            let site = ModuleSiteInfo::configured(scope, child.name().clone(), Some(root_id));
            self.record_site(id, site);
            self.modules.insert(id, module);
        }
        Ok(())
    }

    /// Loads the root module of `scope`'s bar with no parent, and records it as the bar's root.
    fn load_root(
        &mut self,
        scope: &BarScope<'_>,
        root_cfg: &ModuleConfig,
    ) -> Result<ModuleId, cranky_module_runtime::ports::RegistryLoadError> {
        let LoadedModule {
            id: root_id,
            module: root_module,
        } = self.load_single_module(root_cfg, (scope.config(), scope.bar().name()))?;
        let bar = scope.bar();
        self.record_site(
            root_id,
            ModuleSiteInfo::configured(scope, root_cfg.name().clone(), None),
        );
        self.modules.insert(root_id, root_module);
        self.root_modules
            .insert((bar.name().clone(), scope.variant().clone()), root_id);
        Ok(root_id)
    }

    /// Every site whose module is configured under `name`, with that
    /// configuration.
    fn configs_named(&self, name: &cranky_primitives::ModuleName) -> Vec<(ModuleId, ModuleConfig)> {
        self.module_configs
            .iter()
            .filter(|(_, cfg)| cfg.name() == name)
            .map(|(id, cfg)| (*id, cfg.clone()))
            .collect()
    }
}

/// The module a lazy spawn of `key` loads: the options `call` passed, over the configuration of
/// the bar the key names.
fn lazy_module_config(
    config: &cranky_config::domain::Config,
    key: &cranky_primitives::ModuleKey,
    call: &ModuleOptions,
) -> ModuleConfig {
    config.bars().get(key.bar()).map_or_else(
        || ModuleConfig::new(key.name().clone(), call.clone()),
        |bar| {
            let variant = bar.in_variant(key.variant());
            BarScope::new(config, &variant)
                .in_variant(key.variant().clone())
                .module(key.name(), call)
        },
    )
}

/// The registry error a failed script lookup stands for.
fn registry_load_error(
    error: crate::app::builtins::BuiltinError,
) -> cranky_module_runtime::ports::RegistryLoadError {
    use crate::app::builtins::BuiltinError;
    use cranky_module_runtime::ports::RegistryLoadError;

    match error {
        BuiltinError::ModuleNotFound { module_name, .. } => {
            RegistryLoadError::ModuleNotFound(module_name)
        }
        BuiltinError::UnsupportedEngine {
            engine,
            module_name,
        } => RegistryLoadError::UnsupportedEngine {
            engine,
            module_name,
        },
    }
}

/// Logs the sheets the module `config` names depends on, under its new `id`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_style_dependencies(config: &ModuleConfig, id: ModuleId, mod_styles: &[StyleSheetName]) {
    tracing::debug!(
        module = %config.name().as_str(),
        id = %id,
        styles = ?mod_styles.iter().map(cranky_render::styling::domain::StyleSheetName::as_str).collect::<Vec<_>>(),
        "Registered module style dependencies"
    );
}

/// `ctx` with the key of its `site`, when it has one.
fn keyed<
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
>(
    ctx: cranky_module_runtime::application::ModuleContext<LS, DS, US>,
    site: Option<&ModuleSiteInfo>,
) -> cranky_module_runtime::application::ModuleContext<LS, DS, US> {
    match site {
        Some(site_info) => ctx.with_key(site_info.key.clone()),
        None => ctx,
    }
}

/// The bounds a module reads, one entry per monitor.
type BoundsReceiver = tokio::sync::watch::Receiver<
    std::collections::HashMap<cranky_primitives::MonitorId, cranky_primitives::ChildBounds>,
>;

impl WatchLayoutSender {
    /// A sender for one module, with what that module reads: its bounds and the numbers of the
    /// renders it is asked for.
    fn channels() -> (Self, BoundsReceiver, tokio::sync::watch::Receiver<u64>) {
        let (tx, layout_rx) = tokio::sync::watch::channel(HashMap::new());
        let (requests, requests_rx) = tokio::sync::watch::channel(0);
        (Self { tx, requests }, layout_rx, requests_rx)
    }
}

pub(super) struct WatchLayoutSender {
    tx: tokio::sync::watch::Sender<
        std::collections::HashMap<cranky_primitives::MonitorId, cranky_primitives::ChildBounds>,
    >,
    requests: tokio::sync::watch::Sender<u64>,
}

impl cranky_module_runtime::ports::LayoutSender for WatchLayoutSender {
    fn send_layout(
        &self,
        layout: std::collections::HashMap<
            cranky_primitives::MonitorId,
            cranky_primitives::ChildBounds,
        >,
    ) {
        let _ = self.tx.send(layout);
    }

    fn request_render(&self, number: u64) {
        let _ = self.requests.send(number);
    }
}

#[async_trait::async_trait]
impl<
    Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
> ModuleRegistryPort<Fact, LS, DS, US, WatchLayoutSender> for ModuleRegistry
{
    fn spawn_variant(
        &mut self,
        variant: &(BarName, ContentVariant),
        setup: cranky_module_runtime::ports::ModuleSetup<'_, Fact, LS, DS, US>,
    ) -> Result<
        std::collections::HashMap<ModuleId, WatchLayoutSender>,
        cranky_module_runtime::ports::RegistryLoadError,
    > {
        self.load_and_spawn_variant(variant, &setup)
    }

    fn drop_variant(&mut self, variant: &(BarName, ContentVariant)) -> Vec<ModuleId> {
        self.forget_variant(variant)
    }

    fn root_modules(&self) -> &std::collections::BTreeMap<(BarName, ContentVariant), ModuleId> {
        &self.root_modules
    }

    fn module_ids(&self) -> &[ModuleId] {
        &self.module_ids
    }

    fn module_names(&self) -> HashMap<ModuleId, cranky_primitives::ModuleName> {
        self.sites
            .iter()
            .map(|(id, site)| (*id, site.key.name().clone()))
            .collect()
    }

    fn name_to_ids(&self) -> &HashMap<cranky_primitives::ModuleName, Vec<ModuleId>> {
        &self.name_to_ids
    }

    fn module_keys(&self) -> HashMap<ModuleId, cranky_primitives::ModuleKey> {
        self.sites
            .iter()
            .map(|(id, site)| (*id, site.key.clone()))
            .collect()
    }

    fn resolve_site(
        &self,
        parent: Option<ModuleId>,
        key: &cranky_primitives::ModuleKey,
    ) -> Option<ModuleId> {
        self.site_index
            .get(&cranky_primitives::ModuleSite::new(parent, key.clone()))
            .copied()
    }

    fn parent_of(&self, id: ModuleId) -> Option<ModuleId> {
        self.sites.get(&id).and_then(ModuleSiteInfo::parent)
    }

    fn spawn_module(
        &mut self,
        site: cranky_module_runtime::ports::LazySite,
        setup: cranky_module_runtime::ports::ModuleSetup<'_, Fact, LS, DS, US>,
    ) -> Result<
        cranky_module_runtime::ports::SpawnedModule<WatchLayoutSender>,
        cranky_module_runtime::ports::RegistryLoadError,
    > {
        self.spawn_module_lazy(site, &setup)
    }

    fn load(
        &mut self,
        config: &cranky_config::domain::Config,
    ) -> Result<(), cranky_module_runtime::ports::RegistryLoadError> {
        self.clear();
        // Before any module renders, so no picture is read under the limits of the last one.
        self.image_limits.set(image_limits(config));

        for bar in config.bars().iter().filter(|bar| !bar.has_content_rules()) {
            self.load_bar(&BarScope::new(config, bar))?;
        }

        Ok(())
    }

    fn spawn_all(
        &mut self,
        deps: &cranky_module_runtime::ports::ModuleRuntimeDependencies<Fact, LS, DS, US>,
    ) -> std::collections::HashMap<ModuleId, WatchLayoutSender> {
        let mut layout_senders: std::collections::HashMap<ModuleId, WatchLayoutSender> =
            std::collections::HashMap::new();

        for (id, module) in std::mem::take(&mut self.modules) {
            let (sender, _) = self.spawn_site_actor(LoadedModule { id, module }, deps);
            layout_senders.insert(id, sender);
        }

        layout_senders
    }

    fn reload_module(
        &mut self,
        name: &cranky_primitives::ModuleName,
        setup: cranky_module_runtime::ports::ModuleSetup<'_, Fact, LS, DS, US>,
    ) -> Result<
        std::collections::HashMap<ModuleId, WatchLayoutSender>,
        cranky_module_runtime::ports::RegistryLoadError,
    > {
        let (config, deps) = (setup.config(), setup.deps());

        let mut new_senders: std::collections::HashMap<ModuleId, WatchLayoutSender> =
            std::collections::HashMap::new();

        for (id, cfg) in self.configs_named(name) {
            let bar = self
                .sites
                .get(&id)
                .map_or_else(BarName::main, |site| site.key.bar().clone());
            let module = self.instantiate_module(&cfg, (config, &bar))?;
            self.record_style_dependencies(cfg.name(), module.styles());
            self.library_records.insert(id, module.library_record());
            self.record_signal_subscriptions(id, module.as_ref());

            let (sender, _) = self.spawn_site_actor(LoadedModule { id, module }, deps);
            new_senders.insert(id, sender);
        }

        Ok(new_senders)
    }

    fn modules_using_style(&self, sheet: &StyleSheetName) -> Vec<cranky_primitives::ModuleName> {
        self.modules_using_style(sheet)
    }

    fn modules_using_library(&self, name: &str) -> Vec<cranky_primitives::ModuleName> {
        self.modules_using_library(name)
    }

    fn clear(&mut self) {
        self.clear();
    }

    fn take_panic_reports(
        &mut self,
    ) -> Option<tokio::sync::mpsc::UnboundedReceiver<cranky_module_runtime::ports::ModulePanic>>
    {
        self.panic_rx.take()
    }

    async fn register_dbus_subscriptions(
        &self,
        dbus: &mut cranky_dbus::subscription_manager::DbusSubscriptionManager,
    ) {
        for sub in &self.dbus_subscriptions {
            if let Err(error) = dbus.subscribe(sub.clone()).await {
                tracing::error!("Failed to subscribe to DBus: {error}");
            }
        }
    }

    fn active_signal_subscriptions(
        &self,
    ) -> &std::collections::HashSet<cranky_events::signals::SignalKind> {
        &self.active_signals
    }
}

/// The limits the `[images]` table of `config` puts on pictures.
const fn image_limits(config: &cranky_config::domain::Config) -> ImageLimits {
    let images = config.images();
    ImageLimits::new(
        images.max_side(),
        images.max_source_bytes(),
        images.cache_entries(),
    )
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl WatchLayoutSender {
        /// A sender with the requests it is asked, for a test that answers them.
        #[must_use]
        pub(crate) fn observed() -> (Self, tokio::sync::watch::Receiver<u64>) {
            let (requests, asked) = tokio::sync::watch::channel(0);
            let tx = tokio::sync::watch::channel(std::collections::HashMap::new()).0;
            (Self { tx, requests }, asked)
        }

        #[must_use]
        pub(crate) fn new(
            tx: tokio::sync::watch::Sender<
                std::collections::HashMap<
                    cranky_primitives::MonitorId,
                    cranky_primitives::ChildBounds,
                >,
            >,
        ) -> Self {
            let requests = tokio::sync::watch::channel(0).0;
            Self { tx, requests }
        }
    }

    impl ModuleSiteInfo {
        #[must_use]
        pub(super) const fn surface(&self) -> cranky_primitives::LayoutSurface {
            self.surface
        }
    }
}
