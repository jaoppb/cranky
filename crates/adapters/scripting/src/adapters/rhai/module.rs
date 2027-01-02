//! The Rhai module type: a compiled script and the scope it keeps between calls.
use super::api::register_rhai_cranky_api;
use super::dsl_audio::register_rhai_audio;
use super::dsl_bar::register_rhai_bar;
use super::dsl_brightness::register_rhai_brightness;
use super::dsl_format::register_rhai_format;
use super::dsl_metrics::register_rhai_metrics;
use super::dsl_mpris::register_rhai_mpris;
use super::dsl_notifications::register_rhai_notifications;
use super::dsl_popup::register_rhai_popup;
use super::dsl_store::register_rhai_store;
use super::dsl_systray::register_rhai_systray_menu;
use super::dsl_time::register_rhai_time;
use super::helpers::create_initial_scope;
use super::library::install_libraries;
use crate::adapters::shared::audio::AudioOutbox;
use crate::adapters::shared::bar_command::BarOutbox;
use crate::adapters::shared::brightness::BrightnessOutbox;
use crate::adapters::shared::library::Libraries;
use crate::adapters::shared::mpris::MprisOutbox;
use crate::adapters::shared::notifications::NotificationOutbox;
use crate::adapters::shared::popup::PopupState;
use crate::adapters::shared::process_watch::ProcessWatchOutbox;
use crate::adapters::shared::script_time::ScriptTime;
use crate::adapters::shared::store::ScriptStore;
use crate::adapters::shared::systray_menu::MenuOutbox;
use crate::adapters::shared::wording::ScriptWording;
use crate::ports::ModuleError;
use cranky_events::signals::SignalKind;
use cranky_module_runtime::ports::BarView;
use cranky_primitives::ScriptMonitorInfo;
use cranky_store::adapters::MemoryStore;
use cranky_store::ports::Store;
use rhai::{AST, Engine, Scope};
use std::sync::{Arc, Mutex};

/// A module backed by a compiled Rhai script and the scope it keeps between calls, running as an
/// `AnyModulePort`.
#[derive(Debug)]
pub struct RhaiModule {
    pub(crate) engine: Mutex<Engine>,
    pub(crate) scope: Mutex<Scope<'static>>,
    pub(crate) ast: AST,
    pub(crate) name: String,
    /// The base bar `bar` describes outside of `render`; set by `init`.
    pub(crate) bar: BarView,
    /// The bar commands `sys.bar` queued and the actor has not taken yet.
    pub(super) bar_outbox: BarOutbox,
    /// The audio requests `sys.audio` queued and the actor has not taken yet.
    pub(super) audio_outbox: AudioOutbox,
    /// The brightness requests `sys.brightness` queued and the actor has not taken yet.
    pub(super) brightness_outbox: BrightnessOutbox,
    /// The `sys.metrics.watch_processes` call the actor has not taken yet.
    pub(super) process_watch: ProcessWatchOutbox,
    /// The controls `sys.mpris` queued and its position watch, which the actor has not taken yet.
    pub(super) mpris: MprisOutbox,
    /// The requests `sys.notifications` queued and the actor has not taken yet.
    pub(super) notifications: NotificationOutbox,
    /// The request `sys.systray` queued and the actor has not taken yet.
    pub(super) menu: MenuOutbox,
    /// The time `sys.format.time` writes and `sys.time` reads.
    pub(super) time: ScriptTime,
    /// The wording `sys.format.remark` follows.
    pub(super) wording: ScriptWording,
    /// The monitors `sys.popup` has the module's popup open on.
    pub(super) popups: PopupState,
    /// The libraries `import` finds, and the names it was asked for.
    pub(super) libraries: Libraries,
    pub(crate) cached_subs: Vec<SignalKind>,
    pub(crate) cached_dbus_subs: Vec<cranky_dbus::domain::DBusSubscription>,
    pub(crate) cached_styles: Vec<cranky_render::styling::domain::StyleSheetName>,
    pub(crate) cached_monitors: Vec<ScriptMonitorInfo>,
}

/// What a script's `sys` calls leave for its module to hand on.
#[derive(Default)]
struct Outboxes {
    bar: BarOutbox,
    audio: AudioOutbox,
    brightness: BrightnessOutbox,
    process_watch: ProcessWatchOutbox,
    mpris: MprisOutbox,
    notifications: NotificationOutbox,
    menu: MenuOutbox,
    time: ScriptTime,
    wording: ScriptWording,
    popup: PopupState,
}

/// An engine with the module API registered, each `sys` call filling its outbox, `import`
/// finding the libraries of `libraries` and `sys.store` reaching the data of `store`.
fn engine_with_api(outboxes: &Outboxes, libraries: &Libraries, store: &ScriptStore) -> Engine {
    let mut engine = Engine::new();
    engine.set_max_expr_depths(0, 0);
    register_rhai_cranky_api(&mut engine);
    register_rhai_bar(&mut engine, &outboxes.bar);
    register_rhai_audio(&mut engine, &outboxes.audio);
    register_rhai_brightness(&mut engine, &outboxes.brightness);
    register_rhai_metrics(&mut engine, &outboxes.process_watch);
    register_rhai_mpris(&mut engine, (&outboxes.mpris, &outboxes.audio));
    register_rhai_format(&mut engine, &outboxes.time, &outboxes.wording);
    register_rhai_time(&mut engine, &outboxes.time);
    register_rhai_popup(&mut engine, &outboxes.popup);
    register_rhai_notifications(&mut engine, &outboxes.notifications);
    register_rhai_systray_menu(&mut engine, &outboxes.menu);
    register_rhai_store(&mut engine, store, &outboxes.brightness);
    install_libraries(&mut engine, libraries);
    engine
}

/// The syntax tree of the script `name`, whose deprecated names `libraries` records.
fn compiled(
    engine: &Engine,
    (name, libraries): (&str, &Libraries),
    source: &str,
) -> Result<rhai::AST, ModuleError> {
    libraries.note_script(source);
    engine
        .compile(source)
        .map_err(|error| ModuleError::Internal {
            message: format!("Failed to compile Rhai script {name}: {error}"),
        })
}

/// The scope of `ast` after its top level ran once in `engine`.
fn top_level_scope(
    engine: &Engine,
    ast: &rhai::AST,
    name: &str,
) -> Result<rhai::Scope<'static>, ModuleError> {
    let mut scope = create_initial_scope();
    engine
        .run_ast_with_scope(&mut scope, ast)
        .map_err(|error| ModuleError::Internal {
            message: format!("Failed to initialize Rhai script scope {name}: {error}"),
        })?;
    Ok(scope)
}

/// The script `name` compiled by `engine`, and the scope its top level left.
fn loaded(
    engine: &Engine,
    (name, libraries): (&str, &Libraries),
    source: &str,
) -> Result<(rhai::AST, rhai::Scope<'static>), ModuleError> {
    let ast = compiled(engine, (name, libraries), source)?;
    let scope = top_level_scope(engine, &ast, name)?;
    Ok((ast, scope))
}

impl RhaiModule {
    /// Compiles `source` and runs its top level once, so compile and top-level errors surface here
    /// rather than from `init`. What `sys.store` saves is forgotten with the module.
    ///
    /// # Errors
    ///
    /// Returns `ModuleError::Internal` if compiling or evaluating the script fails.
    pub fn new(name: String, source: &str) -> Result<Self, ModuleError> {
        let store = Arc::new(MemoryStore::default());
        Self::with_libraries(name, source, (Libraries::none("rhai"), store))
    }

    /// The same as [`new`](Self::new), with `import` finding the libraries of `libraries` and
    /// `sys.store` saving in `store`.
    pub(in crate::adapters) fn with_libraries(
        name: String,
        source: &str,
        (libraries, store): (Libraries, Arc<dyn Store>),
    ) -> Result<Self, ModuleError> {
        let outboxes = Outboxes::default();
        let engine = engine_with_api(&outboxes, &libraries, &ScriptStore::new(store, &name));

        let (ast, scope) = loaded(&engine, (&name, &libraries), source)?;

        Ok(Self {
            engine: Mutex::new(engine),
            scope: Mutex::new(scope),
            ast,
            name,
            bar: BarView::default(),
            bar_outbox: outboxes.bar,
            audio_outbox: outboxes.audio,
            brightness_outbox: outboxes.brightness,
            process_watch: outboxes.process_watch,
            mpris: outboxes.mpris,
            notifications: outboxes.notifications,
            menu: outboxes.menu,
            time: outboxes.time,
            wording: outboxes.wording,
            popups: outboxes.popup,
            libraries,
            cached_subs: Vec::new(),
            cached_dbus_subs: Vec::new(),
            cached_styles: Vec::new(),
            cached_monitors: Vec::new(),
        })
    }
}
