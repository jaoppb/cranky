//! Loading every candidate script of a module, for `config check`, which reports the ones the
//! bar would skip.

use super::{AssetLibraries, BuiltinError, BuiltinModules, script_order, select_engines};
use cranky_assets as assets;
use cranky_assets::AssetOrigin;
use cranky_config::domain::{EngineSelection, FileExtension, ResolutionConfig};
use cranky_env::domain::AppEnvironment;
use cranky_module_runtime::ports::AnyModulePort;
use cranky_primitives::ModuleName;
use cranky_scripting::ports::{ModuleError, ScriptEnginePort};
use cranky_store::adapters::MemoryStore;
use std::sync::Arc;

/// One script of a module and what loading it gave.
pub(in crate::app) struct Trial {
    origin: AssetOrigin,
    extension: String,
    outcome: Result<Box<dyn AnyModulePort>, ModuleError>,
}

impl Trial {
    /// The loaded module, when the engine accepted the script.
    pub(super) fn into_module(self) -> Option<Box<dyn AnyModulePort>> {
        self.outcome.ok()
    }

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

/// The extensions of `engines`, in order.
pub(super) fn extensions_of(engines: &[&dyn ScriptEnginePort]) -> Vec<FileExtension> {
    engines
        .iter()
        .map(|engine| engine.file_extension())
        .collect()
}

/// Loads, lazily and in the order the bar tries them (see [`assets::module_scripts`]), each
/// script of module `name` with one of the extensions of `candidates`, those of `engines`.
///
/// The bar takes the first that loads ([`super::load_first_found`]); `config check` keeps them
/// all. Both go through here, so they cannot disagree on which scripts are candidates.
pub(super) fn candidate_loads<'a>(
    module: (&'a AppEnvironment, &'a ModuleName),
    engines: &'a [&'a dyn ScriptEnginePort],
    candidates: assets::Candidates<'a>,
) -> impl Iterator<Item = Trial> + 'a {
    let (env, name) = module;
    assets::module_scripts(env, name.as_str(), candidates).filter_map(move |script| {
        let engine = engines
            .iter()
            .find(|engine| engine.file_extension().as_str() == script.extension())?;
        Some(Trial {
            origin: script.asset().origin().clone(),
            extension: script.extension().to_owned(),
            outcome: engine.load_module(name.as_str(), script.asset().source()),
        })
    })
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
        lookup: (&AppEnvironment, &ResolutionConfig),
    ) -> Result<Vec<Trial>, BuiltinError> {
        let (env, resolution) = lookup;
        let libraries = AssetLibraries::from_env(env);
        // In memory: a check runs scripts and must not touch the user's data.
        let store = Arc::new(MemoryStore::default());
        let engines = Self::registered_engines(resolution.prefer_engine(), libraries, store);
        let allowed = select_engines(&engines, selection, name)?;
        let extensions = extensions_of(&allowed);
        let extensions: Vec<&str> = extensions.iter().map(FileExtension::as_str).collect();
        let candidates = assets::Candidates::new(&extensions, script_order(resolution.order()));
        Ok(candidate_loads((env, name), &allowed, candidates).collect())
    }
}
