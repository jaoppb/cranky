use crate::features::module_runtime::ports::AnyModulePort;
use std::path::Path;
use thiserror::Error;

mod trial;
pub(super) use trial::Trial;

#[derive(Error, Debug, PartialEq, Eq)]
pub(super) enum BuiltinError {
    #[error("Unsupported engine '{engine}' for module '{module_name}' (expected 'rhai' or 'lua')")]
    UnsupportedEngine {
        engine: String,
        module_name: crate::shared::primitives::ModuleName,
    },
    #[error("Module '{module_name}' not found{engine_suffix}")]
    ModuleNotFound {
        module_name: crate::shared::primitives::ModuleName,
        engine_suffix: String,
    },
}

/// The module script watcher could not be created.
#[derive(Error, Debug, PartialEq, Eq)]
#[error("Failed to create watcher: {0}")]
pub struct ScriptWatchError(String);

pub(super) struct BuiltinModules;

impl BuiltinModules {
    fn registered_engines() -> Vec<Box<dyn crate::shared::scripting::ports::ScriptEnginePort>> {
        vec![
            Box::new(crate::shared::scripting::adapters::LuaEngineAdapter),
            Box::new(crate::shared::scripting::adapters::RhaiEngineAdapter),
        ]
    }

    /// The script extensions of the registered engines, in the order the loader tries them when
    /// no engine is pinned; the module listing resolves with the same order.
    pub(super) fn auto_extensions() -> Vec<String> {
        Self::registered_engines()
            .iter()
            .map(|engine| engine.file_extension().as_str().to_owned())
            .collect()
    }

    /// Finds and instantiates a module matching the given name and engine selection.
    ///
    /// # Errors
    ///
    /// Returns [`BuiltinError::UnsupportedEngine`] if the explicit engine is unknown, or
    /// [`BuiltinError::ModuleNotFound`] if no script matching the name and engine could be found
    /// or loaded.
    pub(crate) fn find_module(
        name: &crate::shared::primitives::ModuleName,
        selection: &crate::shared::config::domain::EngineSelection,
        app_env: &crate::shared::env::domain::AppEnvironment,
    ) -> Result<Box<dyn AnyModulePort>, BuiltinError> {
        let engines = Self::registered_engines();
        let target_engines = select_engines(&engines, selection, name)?;

        load_first_found(app_env, &target_engines, name).ok_or_else(|| not_found(name, selection))
    }

    /// Watches the user module directory, and the `widgets/` of the assets directory when there
    /// is one, for changes and triggers reloads.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptWatchError`] if creating the file watcher fails.
    pub(crate) fn watch_scripts(
        command_tx: std::sync::Arc<dyn crate::app::commands::SystemCommandSender>,
        app_env: &crate::shared::env::domain::AppEnvironment,
    ) -> Result<Box<dyn notify::Watcher>, ScriptWatchError> {
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            reload_modified_scripts(res, command_tx.as_ref());
        })
        .map_err(|error| ScriptWatchError(error.to_string()))?;

        watch_if_present(&mut watcher, &app_env.config_dir().modules_dir());
        if let Some(assets_dir) = app_env.assets_dir() {
            watch_if_present(&mut watcher, &assets_dir.widgets_dir());
        }

        Ok(Box::new(watcher))
    }
}

/// The engines of `engines` that `selection` allows, in registration order.
///
/// # Errors
///
/// Returns [`BuiltinError::UnsupportedEngine`] if `selection` names an engine that is not
/// registered.
fn select_engines<'engines>(
    engines: &'engines [Box<dyn crate::shared::scripting::ports::ScriptEnginePort>],
    selection: &crate::shared::config::domain::EngineSelection,
    name: &crate::shared::primitives::ModuleName,
) -> Result<Vec<&'engines dyn crate::shared::scripting::ports::ScriptEnginePort>, BuiltinError> {
    let registered = engines.iter().map(AsRef::as_ref);
    match selection {
        crate::shared::config::domain::EngineSelection::Auto => Ok(registered.collect()),
        crate::shared::config::domain::EngineSelection::Explicit(id) => {
            let matching: Vec<_> = registered.filter(|engine| &engine.id() == id).collect();
            if matching.is_empty() {
                return Err(BuiltinError::UnsupportedEngine {
                    engine: id.as_str().to_string(),
                    module_name: name.clone(),
                });
            }
            Ok(matching)
        }
    }
}

/// The first module named `name` that loads, from the scripts of `env`'s three places in the
/// order of [`crate::shared::assets::module_scripts`], each place trying every one of `engines`
/// in order; a script that fails to load is skipped.
fn load_first_found(
    env: &crate::shared::env::domain::AppEnvironment,
    engines: &[&dyn crate::shared::scripting::ports::ScriptEnginePort],
    name: &crate::shared::primitives::ModuleName,
) -> Option<Box<dyn AnyModulePort>> {
    let extensions: Vec<_> = engines
        .iter()
        .map(|engine| engine.file_extension())
        .collect();
    let extensions: Vec<&str> = extensions
        .iter()
        .map(crate::shared::config::domain::FileExtension::as_str)
        .collect();
    crate::shared::assets::module_scripts(env, name.as_str(), &extensions).find_map(|script| {
        let engine = engines
            .iter()
            .find(|engine| engine.file_extension().as_str() == script.extension())?;
        engine
            .load_module(name.as_str(), script.asset().source())
            .ok()
    })
}

/// The error for a module `name` that no allowed engine found, naming the engine when
/// `selection` pins one.
fn not_found(
    name: &crate::shared::primitives::ModuleName,
    selection: &crate::shared::config::domain::EngineSelection,
) -> BuiltinError {
    let engine_suffix = selection
        .as_explicit()
        .map_or_else(String::new, |id| format!(" (engine: {})", id.as_str()));

    BuiltinError::ModuleNotFound {
        module_name: name.clone(),
        engine_suffix,
    }
}

/// Asks for a reload of every module whose script the watcher event `res` reports modified.
fn reload_modified_scripts(
    res: notify::Result<notify::Event>,
    command_tx: &dyn crate::app::commands::SystemCommandSender,
) {
    if let Ok(event) = res
        && event.kind.is_modify()
    {
        for path in event.paths {
            reload_script(&path, command_tx);
        }
    }
}

/// Asks for a reload of the module the script at `path` defines, named after its file stem; a
/// path with no readable stem is ignored.
fn reload_script(path: &Path, command_tx: &dyn crate::app::commands::SystemCommandSender) {
    if let Some(stem) = path.file_stem().and_then(|file_stem| file_stem.to_str()) {
        log_script_modified(path);
        command_tx.send_system_command(crate::app::commands::SystemCommand::ReloadModule(
            crate::shared::primitives::ModuleName::new(stem),
        ));
    }
}

/// Logs that the script at `path` changed on disk.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_script_modified(path: &Path) {
    tracing::debug!("Script modified: {path:?}");
}

/// Watches `dir`, without recursion, when it exists; a directory that cannot be watched is
/// ignored.
fn watch_if_present(watcher: &mut impl notify::Watcher, dir: &Path) {
    if dir.exists() {
        let _ = watcher.watch(dir, notify::RecursiveMode::NonRecursive);
    }
}

#[cfg(test)]
mod assets_dir_tests;
#[cfg(test)]
mod tests;
