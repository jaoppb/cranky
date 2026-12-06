//! The Rhai module type: a compiled script and the scope it keeps between calls.
use super::api::register_rhai_cranky_api;
use super::helpers::create_initial_scope;
use crate::adapters::scripting::ports::ModuleError;
use crate::shared::events::signals::SignalKind;
use crate::shared::primitives::ScriptMonitorInfo;
use rhai::{AST, Engine, Scope};
use std::sync::Mutex;

/// A module backed by a compiled Rhai script and the scope it keeps between calls, running as an
/// `AnyModulePort`.
#[derive(Debug)]
pub struct RhaiModule {
    pub(crate) engine: Mutex<Engine>,
    pub(crate) scope: Mutex<Scope<'static>>,
    pub(crate) ast: AST,
    pub(crate) name: String,
    pub(crate) cached_subs: Vec<SignalKind>,
    pub(crate) cached_dbus_subs: Vec<crate::shared::dbus::domain::DBusSubscription>,
    pub(crate) cached_styles: Vec<crate::features::render::styling::domain::StyleSheetName>,
    pub(crate) cached_monitors: Vec<ScriptMonitorInfo>,
}

impl RhaiModule {
    /// Compiles `source` and runs its top level once, so compile and top-level errors surface here
    /// rather than from `init`.
    ///
    /// # Errors
    ///
    /// Returns `ModuleError::Internal` if compiling or evaluating the script fails.
    pub fn new(name: String, source: &str) -> Result<Self, ModuleError> {
        let mut engine = Engine::new();
        engine.set_max_expr_depths(0, 0);

        register_rhai_cranky_api(&mut engine);

        let ast = engine
            .compile(source)
            .map_err(|error| ModuleError::Internal {
                message: format!("Failed to compile Rhai script {name}: {error}"),
            })?;

        let mut scope = create_initial_scope();

        if let Err(error) = engine.run_ast_with_scope(&mut scope, &ast) {
            return Err(ModuleError::Internal {
                message: format!("Failed to initialize Rhai script scope {name}: {error}"),
            });
        }

        Ok(Self {
            engine: Mutex::new(engine),
            scope: Mutex::new(scope),
            ast,
            name,
            cached_subs: Vec::new(),
            cached_dbus_subs: Vec::new(),
            cached_styles: Vec::new(),
            cached_monitors: Vec::new(),
        })
    }
}
