//! Registers what a Rhai module script can call, such as the `ui` elements and actions, `sys`,
//! `exec` and `assert`.
//!
//! It also holds the compiled script borrowed together with the engine and scope it runs in.
use super::dsl_elements::{register_rhai_ui_actions, register_rhai_ui_elements};
use super::dsl_sys::register_rhai_sys;
use crate::adapters::shared::sys::run_shell_command;
use rhai::{AST, Dynamic, Engine, Scope};

/// Registers the `cranky`, `ui`, `signals`, `config`, and `sys` APIs in a Rhai `Engine`.
pub(crate) fn register_rhai_cranky_api(engine: &mut Engine) {
    register_rhai_ui_elements(engine);
    register_rhai_ui_actions(engine);
    super::dsl_hyprland::register_rhai_hyprland(engine);
    super::dsl_mpris::register_rhai_mpris(engine);
    register_rhai_sys(engine);

    // Standalone exec for backwards compatibility
    engine.register_fn("exec", |cmd: String| run_shell_command(&cmd));

    register_rhai_assertions(engine);
}

/// Registers `assert(cond)` and `assert(cond, msg)`, which fail the script when `cond` is false.
fn register_rhai_assertions(engine: &mut Engine) {
    engine.register_fn(
        "assert",
        |cond: bool| -> Result<(), Box<rhai::EvalAltResult>> {
            if !cond {
                return Err(assertion_failed("Assertion failed in Rhai script".to_string()).into());
            }
            Ok(())
        },
    );
    engine.register_fn(
        "assert",
        |cond: bool, msg: String| -> Result<(), Box<rhai::EvalAltResult>> {
            if !cond {
                return Err(
                    assertion_failed(format!("Assertion failed in Rhai script: {msg}")).into(),
                );
            }
            Ok(())
        },
    );
}

/// The runtime error a failed assertion raises, carrying `message`.
fn assertion_failed(message: String) -> rhai::EvalAltResult {
    rhai::EvalAltResult::ErrorRuntime(Dynamic::from(message), rhai::Position::NONE)
}

/// One module's compiled script with the engine and the scope it runs in, as each call into the
/// script needs all three; the Rhai counterpart of the `Lua` state the Lua adapter passes.
pub(super) struct RhaiScript<'a> {
    engine: &'a Engine,
    scope: &'a mut Scope<'static>,
    ast: &'a AST,
}

impl<'a> RhaiScript<'a> {
    pub(super) const fn new(
        engine: &'a Engine,
        scope: &'a mut Scope<'static>,
        ast: &'a AST,
    ) -> Self {
        Self { engine, scope, ast }
    }

    pub(super) const fn engine(&self) -> &Engine {
        self.engine
    }

    pub(super) const fn scope_mut(&mut self) -> &mut Scope<'static> {
        self.scope
    }

    /// The engine, scope and script together, as `Engine::call_fn` takes them.
    pub(super) const fn parts(&mut self) -> (&Engine, &mut Scope<'static>, &AST) {
        (self.engine, self.scope, self.ast)
    }
}
