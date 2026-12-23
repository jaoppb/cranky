use cranky_config::domain::{EngineSelection, PreferredEngine, ResolutionConfig, ResolutionOrder};
use cranky_module_runtime::ports::AnyModulePort;
use cranky_render::styling::adapters::late_watcher::LateWatcher;
use notify::Watcher;
use std::path::Path;
use thiserror::Error;

mod trial;
pub(super) use trial::Trial;

#[derive(Error, Debug, PartialEq, Eq)]
pub(super) enum BuiltinError {
    #[error("Unsupported engine '{engine}' for module '{module_name}' (expected 'rhai' or 'lua')")]
    UnsupportedEngine {
        engine: String,
        module_name: cranky_primitives::ModuleName,
    },
    #[error("Module '{module_name}' not found{engine_suffix}")]
    ModuleNotFound {
        module_name: cranky_primitives::ModuleName,
        engine_suffix: String,
    },
}

/// The module script watcher could not be created.
#[derive(Error, Debug, PartialEq, Eq)]
#[error("Failed to create watcher: {0}")]
pub struct ScriptWatchError(String);

pub(super) struct BuiltinModules;

impl BuiltinModules {
    /// The registered engines, `prefer` first (Lua then Rhai otherwise): the order the loader
    /// tries them when no engine is pinned.
    fn registered_engines(
        prefer: PreferredEngine,
    ) -> Vec<Box<dyn cranky_scripting::ports::ScriptEnginePort>> {
        let mut engines: Vec<Box<dyn cranky_scripting::ports::ScriptEnginePort>> = vec![
            Box::new(cranky_scripting::adapters::LuaEngineAdapter::default()),
            Box::new(cranky_scripting::adapters::RhaiEngineAdapter::default()),
        ];
        engines.sort_by_key(|engine| engine.id().as_str() != prefer.as_str());
        engines
    }

    /// The script extensions `selection` allows, in the order the loader tries them: the pinned
    /// engine's alone, else every engine's with `prefer` first.
    pub(super) fn extensions_for(
        selection: &EngineSelection,
        prefer: PreferredEngine,
    ) -> Vec<String> {
        Self::registered_engines(prefer)
            .iter()
            .filter(|engine| selection.as_explicit().is_none_or(|id| &engine.id() == id))
            .map(|engine| engine.file_extension().as_str().to_owned())
            .collect()
    }

    /// Finds and instantiates a module matching the given name and engine selection, trying the
    /// copies in the order the `[resolution]` table gives.
    ///
    /// # Errors
    ///
    /// Returns [`BuiltinError::UnsupportedEngine`] if the explicit engine is unknown, or
    /// [`BuiltinError::ModuleNotFound`] if no script matching the name and engine could be found
    /// or loaded.
    pub(crate) fn find_module_resolved(
        name: &cranky_primitives::ModuleName,
        selection: &cranky_config::domain::EngineSelection,
        lookup: (&cranky_env::domain::AppEnvironment, &ResolutionConfig),
    ) -> Result<Box<dyn AnyModulePort>, BuiltinError> {
        let (app_env, resolution) = lookup;
        let engines = Self::registered_engines(resolution.prefer_engine());
        let target_engines = select_engines(&engines, selection, name)?;

        load_first_found(app_env, &target_engines, (name, resolution.order()))
            .ok_or_else(|| not_found(name, selection))
    }

    /// Watches the user module directory, and the `widgets/` of the assets directory when there
    /// is one, for changes and triggers reloads.
    ///
    /// # Errors
    ///
    /// Returns [`ScriptWatchError`] if creating the file watcher fails.
    pub(crate) fn watch_scripts(
        command_tx: std::sync::Arc<dyn crate::app::commands::SystemCommandSender>,
        app_env: &cranky_env::domain::AppEnvironment,
    ) -> Result<Box<dyn notify::Watcher>, ScriptWatchError> {
        Ok(Box::new(Self::late_script_watcher(command_tx, app_env)?))
    }

    /// The watcher of [`Self::watch_scripts`], which also watches a directory created after it
    /// started.
    fn late_script_watcher(
        command_tx: std::sync::Arc<dyn crate::app::commands::SystemCommandSender>,
        app_env: &cranky_env::domain::AppEnvironment,
    ) -> Result<LateWatcher, ScriptWatchError> {
        let mut watcher = LateWatcher::new(
            move |res: notify::Result<notify::Event>| {
                reload_modified_scripts(res, command_tx.as_ref());
            },
            notify::Config::default(),
        )
        .map_err(|error| ScriptWatchError(error.to_string()))?;

        let _ = watcher.watch(
            &app_env.config_dir().modules_dir(),
            notify::RecursiveMode::NonRecursive,
        );
        if let Some(assets_dir) = app_env.assets_dir() {
            let _ = watcher.watch(
                &assets_dir.widgets_dir(),
                notify::RecursiveMode::NonRecursive,
            );
        }

        Ok(watcher)
    }
}

/// The engines of `engines` that `selection` allows, in registration order.
///
/// # Errors
///
/// Returns [`BuiltinError::UnsupportedEngine`] if `selection` names an engine that is not
/// registered.
fn select_engines<'engines>(
    engines: &'engines [Box<dyn cranky_scripting::ports::ScriptEnginePort>],
    selection: &cranky_config::domain::EngineSelection,
    name: &cranky_primitives::ModuleName,
) -> Result<Vec<&'engines dyn cranky_scripting::ports::ScriptEnginePort>, BuiltinError> {
    let registered = engines.iter().map(AsRef::as_ref);
    match selection {
        cranky_config::domain::EngineSelection::Auto => Ok(registered.collect()),
        cranky_config::domain::EngineSelection::Explicit(id) => {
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
/// order of [`cranky_assets::module_scripts`] (`order` says how places and `engines` combine);
/// a script that fails to load is skipped.
fn load_first_found(
    env: &cranky_env::domain::AppEnvironment,
    engines: &[&dyn cranky_scripting::ports::ScriptEnginePort],
    (name, order): (&cranky_primitives::ModuleName, ResolutionOrder),
) -> Option<Box<dyn AnyModulePort>> {
    let extensions = trial::extensions_of(engines);
    let extensions: Vec<&str> = extensions
        .iter()
        .map(cranky_config::domain::FileExtension::as_str)
        .collect();
    let candidates = cranky_assets::Candidates::new(&extensions, script_order(order));
    trial::candidate_loads((env, name), engines, candidates).find_map(Trial::into_module)
}

/// The order of [`cranky_assets`] that the configured `order` stands for.
pub(super) const fn script_order(order: ResolutionOrder) -> cranky_assets::ScriptOrder {
    match order {
        ResolutionOrder::LayerFirst => cranky_assets::ScriptOrder::LayerFirst,
        ResolutionOrder::EngineFirst => cranky_assets::ScriptOrder::EngineFirst,
    }
}

/// The error for a module `name` that no allowed engine found, naming the engine when
/// `selection` pins one.
fn not_found(
    name: &cranky_primitives::ModuleName,
    selection: &cranky_config::domain::EngineSelection,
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
            cranky_primitives::ModuleName::new(stem),
        ));
    }
}

/// Logs that the script at `path` changed on disk.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_script_modified(path: &Path) {
    tracing::debug!("Script modified: {path:?}");
}

#[cfg(test)]
mod absent_value_tests;
#[cfg(test)]
mod assets_dir_tests;
#[cfg(test)]
mod bar_action_tests;
#[cfg(test)]
mod bar_tests;
#[cfg(test)]
mod bar_widget_tests;
#[cfg(test)]
mod battery_widget_tests;
#[cfg(test)]
mod brightness_widget_tests;
#[cfg(test)]
mod calendar_widget_tests;
#[cfg(test)]
mod clock_widget_tests;
#[cfg(test)]
mod drawer_toggle_widget_tests;
#[cfg(test)]
mod metrics_card_widget_tests;
#[cfg(test)]
mod metrics_options_tests;
#[cfg(test)]
mod metrics_popup_layout_tests;
#[cfg(test)]
mod metrics_popup_widget_tests;
#[cfg(test)]
mod metrics_widget_tests;
#[cfg(test)]
mod mpris_card_widget_tests;
#[cfg(test)]
mod mpris_popup_widget_tests;
#[cfg(test)]
mod mpris_widget_tests;
#[cfg(test)]
mod palette_tests;
#[cfg(test)]
mod quick_actions_widget_tests;
#[cfg(test)]
mod resolution_tests;
#[cfg(test)]
mod stats_tests;
#[cfg(test)]
mod systray_widget_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod time_table_tests;
#[cfg(test)]
mod vertical_bar_helper_tests;
#[cfg(test)]
mod volume_widget_tests;
#[cfg(test)]
mod workspace_widget_tests;

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl BuiltinModules {
        /// [`Self::find_module_resolved`] with the default `[resolution]`, for tests that do not
        /// care about the order.
        ///
        /// # Errors
        ///
        /// As [`Self::find_module_resolved`].
        pub(crate) fn find_module(
            name: &cranky_primitives::ModuleName,
            selection: &cranky_config::domain::EngineSelection,
            app_env: &cranky_env::domain::AppEnvironment,
        ) -> Result<Box<dyn AnyModulePort>, BuiltinError> {
            Self::find_module_resolved(name, selection, (app_env, &ResolutionConfig::default()))
        }
    }
}
