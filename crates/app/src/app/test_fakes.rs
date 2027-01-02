//! Hand-written stand-ins for the ports `CrankyApp` is driven through in tests.

use crate::app::registry::WatchLayoutSender;
use async_trait::async_trait;
use cranky_canvas::adapters::tiny_skia::TinySkiaCanvasFactory;
use cranky_config::domain::Config;
use cranky_dbus::subscription_manager::DbusSubscriptionManager;
use cranky_events::signals::BarSite;
use cranky_events::signals::SignalKind;
use cranky_events::state::notifications::ActivationToken;
use cranky_events::state::systray::{MenuRequest, SystrayActionCall, SystrayId};
use cranky_module_runtime::ports::{
    LayoutEvent, LayoutSender, LazySite, ModulePanic, ModuleRegistryPort,
    ModuleRuntimeDependencies, ModuleSetup, RegistryLoadError, SpawnedModule,
};
use cranky_primitives::{BarName, ContentVariant, ModuleId, ModuleKey, ModuleName};
use cranky_render::layout_engine::domain::{
    CursorRequest, DisplayCommand, FloatingKind, ShowFloating,
};
use cranky_render::styling::domain::StyleSheetName;
use cranky_render::vdom::domain::UiCommand;
use cranky_systray::ports::{SniPort, SniPortError};
use cranky_wayland::ports::{AppReadModel, DisplayServerError, DisplayServerPort, SurfaceWait};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::Sender;
use tokio::sync::oneshot;

type Deps = ModuleRuntimeDependencies<
    TinySkiaCanvasFactory,
    Sender<LayoutEvent>,
    Sender<DisplayCommand>,
    Sender<UiCommand>,
>;

type Setup<'a> = ModuleSetup<
    'a,
    TinySkiaCanvasFactory,
    Sender<LayoutEvent>,
    Sender<DisplayCommand>,
    Sender<UiCommand>,
>;

/// A bar and one of its content variants.
pub(super) type VariantKey = (BarName, ContentVariant);

/// The only variant of `bar`, the one of a bar with no content rule.
pub(super) fn plain_variant(bar: BarName) -> VariantKey {
    (bar, ContentVariant::none())
}

/// Which actor, if any, `parent` embeds at a key.
type SiteResolver = Box<dyn Fn(Option<ModuleId>, &ModuleKey) -> Option<ModuleId> + Send + Sync>;

/// The parent a site was spawned under, if any.
type ParentLookup = Box<dyn Fn(ModuleId) -> Option<ModuleId> + Send + Sync>;

/// A registry that answers from the data a test puts in its fields.
///
/// Nothing is loaded or spawned: `spawn_all` hands out `senders` once, and
/// `spawn_module` counts its calls in `spawn_module_calls` and keeps what each
/// received in `spawn_requests`. It fails with `ModuleNotFound` unless
/// `spawned_id` is set, in which case it lists that id in `module_ids` and
/// hands out a sender for it.
///
/// `load` fails when `load_failure` names a module; `reload_module` fails for
/// the names in `failing_reloads` and otherwise hands out a fresh sender for
/// every id `name_to_ids` lists under the name; `modules_using_style` answers
/// from `style_users` and `modules_using_library` from `library_users`. `calls` keeps every `clear`, `load`, `spawn_all` and
/// `reload <name>` call, in order.
pub(super) struct FakeRegistry {
    pub(crate) root_modules: std::collections::BTreeMap<VariantKey, ModuleId>,
    /// The ids `spawn_variant` loads for a variant, its root first; a variant missing here fails
    /// to load with `ModuleNotFound`.
    pub(crate) variant_modules: HashMap<VariantKey, Vec<ModuleId>>,
    pub(crate) module_ids: Vec<ModuleId>,
    pub(crate) module_names: HashMap<ModuleId, ModuleName>,
    pub(crate) name_to_ids: HashMap<ModuleName, Vec<ModuleId>>,
    pub(crate) module_keys: HashMap<ModuleId, ModuleKey>,
    pub(crate) senders: HashMap<ModuleId, WatchLayoutSender>,
    pub(crate) resolve_site: SiteResolver,
    pub(crate) parent_of: ParentLookup,
    pub(crate) spawn_module_calls: Arc<AtomicUsize>,
    pub(crate) spawn_requests: Arc<Mutex<Vec<LazySite>>>,
    pub(crate) spawned_id: Option<ModuleId>,
    pub(crate) load_failure: Option<ModuleName>,
    pub(crate) failing_reloads: HashSet<ModuleName>,
    pub(crate) style_users: HashMap<String, Vec<ModuleName>>,
    pub(crate) library_users: HashMap<String, Vec<ModuleName>>,
    pub(crate) calls: Arc<Mutex<Vec<String>>>,
    active_signals: HashSet<SignalKind>,
    /// Where a test reports a panicked module task, as the registry's watchers do.
    pub(crate) panic_tx: tokio::sync::mpsc::UnboundedSender<ModulePanic>,
    panic_rx: Option<tokio::sync::mpsc::UnboundedReceiver<ModulePanic>>,
}

impl Default for FakeRegistry {
    fn default() -> Self {
        let (panic_tx, panic_rx) = tokio::sync::mpsc::unbounded_channel();
        Self {
            root_modules: std::collections::BTreeMap::new(),
            variant_modules: HashMap::new(),
            module_ids: Vec::new(),
            module_names: HashMap::new(),
            name_to_ids: HashMap::new(),
            module_keys: HashMap::new(),
            senders: HashMap::new(),
            resolve_site: Box::new(|_, _| None),
            parent_of: Box::new(|_| None),
            spawn_module_calls: Arc::new(AtomicUsize::new(0)),
            spawn_requests: Arc::new(Mutex::new(Vec::new())),
            spawned_id: None,
            load_failure: None,
            failing_reloads: HashSet::new(),
            style_users: HashMap::new(),
            library_users: HashMap::new(),
            calls: Arc::new(Mutex::new(Vec::new())),
            active_signals: HashSet::new(),
            panic_tx,
            panic_rx: Some(panic_rx),
        }
    }
}

impl FakeRegistry {
    /// Makes `active_signal_subscriptions` list `kind`.
    pub(crate) fn subscribe_to(&mut self, kind: SignalKind) {
        self.active_signals.insert(kind);
    }

    fn record(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }
}

#[async_trait]
impl
    ModuleRegistryPort<
        TinySkiaCanvasFactory,
        Sender<LayoutEvent>,
        Sender<DisplayCommand>,
        Sender<UiCommand>,
        WatchLayoutSender,
    > for FakeRegistry
{
    fn load(&mut self, _config: &Config) -> Result<(), RegistryLoadError> {
        self.record("load".to_string());
        self.load_failure
            .clone()
            .map_or(Ok(()), |name| Err(RegistryLoadError::ModuleNotFound(name)))
    }

    fn spawn_all(&mut self, _deps: &Deps) -> HashMap<ModuleId, WatchLayoutSender> {
        self.record("spawn_all".to_string());
        std::mem::take(&mut self.senders)
    }

    fn reload_module(
        &mut self,
        name: &ModuleName,
        _setup: Setup<'_>,
    ) -> Result<HashMap<ModuleId, WatchLayoutSender>, RegistryLoadError> {
        self.record(format!("reload {}", name.as_str()));
        if self.failing_reloads.contains(name) {
            return Err(RegistryLoadError::ModuleNotFound(name.clone()));
        }
        let ids = self.name_to_ids.get(name).cloned().unwrap_or_default();
        Ok(ids
            .into_iter()
            .map(|id| {
                let (layout_tx, _layout_rx) = tokio::sync::watch::channel(HashMap::new());
                (id, WatchLayoutSender::new(layout_tx))
            })
            .collect())
    }

    fn spawn_variant(
        &mut self,
        variant: &VariantKey,
        _setup: Setup<'_>,
    ) -> Result<HashMap<ModuleId, WatchLayoutSender>, RegistryLoadError> {
        self.record(format!("spawn_variant {}{}", variant.0, variant.1));
        let ids = self.variant_modules.get(variant).cloned().ok_or_else(|| {
            RegistryLoadError::ModuleNotFound(ModuleName::new(variant.0.as_str()))
        })?;
        if let Some(root) = ids.first() {
            self.root_modules.insert(variant.clone(), *root);
        }
        self.module_ids.extend(ids.iter().copied());
        Ok(ids
            .into_iter()
            .map(|id| {
                let (layout_tx, _layout_rx) = tokio::sync::watch::channel(HashMap::new());
                (id, WatchLayoutSender::new(layout_tx))
            })
            .collect())
    }

    fn drop_variant(&mut self, variant: &VariantKey) -> Vec<ModuleId> {
        self.record(format!("drop_variant {}{}", variant.0, variant.1));
        self.root_modules.remove(variant);
        let ids = self
            .variant_modules
            .get(variant)
            .cloned()
            .unwrap_or_default();
        self.module_ids.retain(|id| !ids.contains(id));
        ids
    }

    fn root_modules(&self) -> &std::collections::BTreeMap<VariantKey, ModuleId> {
        &self.root_modules
    }

    fn module_ids(&self) -> &[ModuleId] {
        &self.module_ids
    }

    fn module_names(&self) -> HashMap<ModuleId, ModuleName> {
        self.module_names.clone()
    }

    fn name_to_ids(&self) -> &HashMap<ModuleName, Vec<ModuleId>> {
        &self.name_to_ids
    }

    fn module_keys(&self) -> HashMap<ModuleId, ModuleKey> {
        self.module_keys.clone()
    }

    fn resolve_site(&self, parent: Option<ModuleId>, key: &ModuleKey) -> Option<ModuleId> {
        (self.resolve_site)(parent, key)
    }

    fn parent_of(&self, id: ModuleId) -> Option<ModuleId> {
        (self.parent_of)(id)
    }

    fn spawn_module(
        &mut self,
        site: LazySite,
        _setup: Setup<'_>,
    ) -> Result<SpawnedModule<WatchLayoutSender>, RegistryLoadError> {
        self.spawn_module_calls.fetch_add(1, Ordering::SeqCst);
        let error = RegistryLoadError::ModuleNotFound(site.key().name().clone());
        if let Ok(mut requests) = self.spawn_requests.lock() {
            requests.push(site);
        }
        let id = self.spawned_id.ok_or(error)?;
        self.module_ids.push(id);
        let (layout_tx, _layout_rx) = tokio::sync::watch::channel(HashMap::new());
        Ok(SpawnedModule::new(id, WatchLayoutSender::new(layout_tx)))
    }

    fn modules_using_style(&self, sheet: &StyleSheetName) -> Vec<ModuleName> {
        self.style_users
            .get(sheet.as_str())
            .cloned()
            .unwrap_or_default()
    }

    fn modules_using_library(&self, name: &str) -> Vec<ModuleName> {
        self.library_users.get(name).cloned().unwrap_or_default()
    }

    fn clear(&mut self) {
        self.record("clear".to_string());
    }

    fn take_panic_reports(&mut self) -> Option<tokio::sync::mpsc::UnboundedReceiver<ModulePanic>> {
        self.panic_rx.take()
    }

    async fn register_dbus_subscriptions(&self, _dbus: &mut DbusSubscriptionManager) {}

    fn active_signal_subscriptions(&self) -> &HashSet<SignalKind> {
        &self.active_signals
    }
}

/// What one `wait_for_events` call resolves to.
type WaitOutcome = Pin<Box<dyn Future<Output = Result<(), DisplayServerError>> + Send>>;

/// A display server whose only scripted behaviour is `wait_for_events`, which
/// is what ends `CrankyApp::run`; every other request succeeds, and
/// `render_all` calls are counted.
pub(super) struct FakeDisplayServer {
    pub(crate) wait_for_events: Box<dyn FnMut() -> WaitOutcome + Send + Sync>,
    /// How many times `render_all` was called.
    pub(crate) renders: Arc<AtomicUsize>,
}

impl FakeDisplayServer {
    /// A server whose first `wait_for_events` fails with `reason`.
    pub(crate) fn failing(reason: &'static str) -> Self {
        Self {
            wait_for_events: Box::new(move || {
                Box::pin(std::future::ready(Err(DisplayServerError::Internal(
                    reason.to_string(),
                ))))
            }),
            renders: Arc::new(AtomicUsize::new(0)),
        }
    }
}

#[async_trait]
impl DisplayServerPort for FakeDisplayServer {
    async fn wait_for_events(&mut self) -> Result<(), DisplayServerError> {
        (self.wait_for_events)().await
    }

    fn dispatch_pending(&mut self) -> Result<(), DisplayServerError> {
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DisplayServerError> {
        Ok(())
    }

    fn render_all<Snd: LayoutSender + 'static>(
        &mut self,
        _read_model: &AppReadModel,
        _layout_senders: &HashMap<ModuleId, Snd>,
    ) -> Result<(), DisplayServerError> {
        self.renders.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn waiting_surfaces(&self) -> Vec<SurfaceWait> {
        Vec::new()
    }

    fn release_surfaces(&mut self, _sites: &[BarSite]) -> Result<(), DisplayServerError> {
        Ok(())
    }

    fn show_floating_surface(&mut self, _floating: ShowFloating) -> Result<(), DisplayServerError> {
        Ok(())
    }

    fn hide_floating_surface(&mut self, _kind: &FloatingKind) -> Result<(), DisplayServerError> {
        Ok(())
    }

    fn request_activation_token(&mut self) -> oneshot::Receiver<ActivationToken> {
        oneshot::channel().1
    }

    fn set_cursor(&mut self, _request: &CursorRequest) -> Result<(), DisplayServerError> {
        Ok(())
    }
}

/// A systray host that accepts every request.
pub(super) struct FakeSni;

#[async_trait]
impl SniPort for FakeSni {
    async fn start(&mut self) -> Result<(), SniPortError> {
        Ok(())
    }

    async fn menu_request(&self, _request: MenuRequest) {}

    async fn trigger_action(
        &self,
        _id: &SystrayId,
        _call: &SystrayActionCall,
    ) -> Result<(), SniPortError> {
        Ok(())
    }
}

/// The key of the only instance of the module `name` in the `main` bar.
pub(super) fn main_key(name: impl Into<ModuleName>) -> ModuleKey {
    ModuleKey::from_name(cranky_primitives::BarName::main(), name)
}
