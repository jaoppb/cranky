//! Loading every candidate script of a module, for `config check`, which reports the ones the
//! bar would skip.

use super::{BuiltinError, BuiltinModules, select_engines};
use crate::features::module_runtime::ports::AnyModulePort;
use crate::shared::assets::{self, AssetOrigin};
use crate::shared::config::domain::{EngineSelection, FileExtension};
use crate::shared::env::domain::AppEnvironment;
use crate::shared::primitives::ModuleName;
use crate::shared::scripting::ports::ModuleError;

/// One script of a module and what loading it gave.
pub(in crate::app) struct Trial {
    origin: AssetOrigin,
    extension: String,
    outcome: Result<Box<dyn AnyModulePort>, ModuleError>,
}

impl Trial {
    /// Where the script was read from, its extension (which names its engine), and the loaded
    /// module or why the engine rejected the script.
    pub(in crate::app) fn into_parts(
        self,
    ) -> (
        AssetOrigin,
        String,
        Result<Box<dyn AnyModulePort>, ModuleError>,
    ) {
        (self.origin, self.extension, self.outcome)
    }
}

impl BuiltinModules {
    /// Loads every script of `name` that `selection` allows, in the order the bar tries them, and
    /// keeps the failures the bar would skip over.
    ///
    /// # Errors
    ///
    /// Returns [`BuiltinError::UnsupportedEngine`] if `selection` names an engine that is not
    /// registered.
    pub(in crate::app) fn trial_loads(
        name: &ModuleName,
        selection: &EngineSelection,
        env: &AppEnvironment,
    ) -> Result<Vec<Trial>, BuiltinError> {
        let engines = Self::registered_engines();
        let allowed = select_engines(&engines, selection, name)?;
        let extensions: Vec<FileExtension> = allowed
            .iter()
            .map(|engine| engine.file_extension())
            .collect();
        let extensions: Vec<&str> = extensions.iter().map(FileExtension::as_str).collect();
        Ok(assets::module_scripts(env, name.as_str(), &extensions)
            .filter_map(|script| {
                let engine = allowed
                    .iter()
                    .find(|engine| engine.file_extension().as_str() == script.extension())?;
                Some(Trial {
                    origin: script.asset().origin().clone(),
                    extension: script.extension().to_owned(),
                    outcome: engine.load_module(name.as_str(), script.asset().source()),
                })
            })
            .collect())
    }
}
