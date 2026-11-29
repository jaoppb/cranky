//! The modules `config check` loads, and the problems with their scripts.

use super::report::{Kind, Problem};
use crate::app::builtins::{BuiltinModules, Trial};
use crate::app::registry::root_section_module_names;
use crate::features::module_runtime::ports::AnyModulePort;
use crate::features::styling::domain::StyleSheetName;
use crate::shared::assets::AssetOrigin;
use crate::shared::config::domain::{Config, ModuleConfig};
use crate::shared::env::domain::AppEnvironment;
use crate::shared::primitives::{ModuleName, ModuleOptions};
use std::collections::HashSet;
use std::path::Path;

/// The script the bar would use for a module, with the place it was read from.
type Chosen = (AssetOrigin, Box<dyn AnyModulePort>);

/// What loading one module gave: its problems, and the sheets its `metadata()` declares.
#[derive(Default)]
pub(super) struct Outcome {
    pub(super) problems: Vec<Problem>,
    pub(super) styles: Vec<StyleSheetName>,
}

impl Outcome {
    fn failed(problem: Problem) -> Self {
        Self {
            problems: vec![problem],
            styles: Vec::new(),
        }
    }
}

/// The modules the bar loads: the root, every enabled `[modules.*]` entry, and the modules the
/// root's `left`, `center` and `right` name, with default options, when not configured.
pub(super) fn configured(config: &Config) -> Vec<ModuleConfig> {
    let root_name = config.root().name();
    let root =
        config.modules().get(root_name).cloned().unwrap_or_else(|| {
            ModuleConfig::new(root_name.clone(), config.root().options().clone())
        });
    let mut children: Vec<&ModuleConfig> = config
        .modules()
        .modules()
        .values()
        .filter(|module| module.is_enabled() && module.name() != root_name)
        .collect();
    children.sort_by(|left, right| left.name().as_str().cmp(right.name().as_str()));
    let mut seen: HashSet<ModuleName> = HashSet::from([root_name.clone()]);
    seen.extend(children.iter().map(|module| module.name().clone()));
    let sections = root_section_module_names(config)
        .filter(|name| seen.insert(name.clone()))
        .map(|name| ModuleConfig::new(name, ModuleOptions::default()));
    std::iter::once(root)
        .chain(children.into_iter().cloned())
        .chain(sections)
        .collect()
}

/// Loads the scripts of `module` as the bar does, and reports each one that fails, whether or
/// not a later one loads, then runs `init()` of the one the bar would use.
pub(super) fn check(module: &ModuleConfig, config: &Config, env: &AppEnvironment) -> Outcome {
    let trials = match trials_of(module, env) {
        Ok(trials) => trials,
        Err(problem) => return Outcome::failed(problem),
    };
    let (chosen, mut problems) = sort_trials(module.name(), trials);
    let mut styles = Vec::new();
    if let Some((origin, loaded)) = chosen {
        match init(loaded, (module, config), &origin) {
            Ok(declared) => styles = declared,
            Err(problem) => problems.push(problem),
        }
    }
    Outcome { problems, styles }
}

/// Every script of `module` the bar would try, or the problem that there is none to try.
fn trials_of(module: &ModuleConfig, env: &AppEnvironment) -> Result<Vec<Trial>, Problem> {
    let name = module.name().as_str();
    let trials = BuiltinModules::trial_loads(module.name(), module.engine(), env)
        .map_err(|error| Problem::new(Kind::Module, name, error.to_string()))?;
    if trials.is_empty() {
        return Err(Problem::new(Kind::Module, name, "no script found"));
    }
    Ok(trials)
}

/// The first script of `trials` that loaded, with where it came from, which the bar would use,
/// and a problem for each one that did not.
fn sort_trials(name: &ModuleName, trials: Vec<Trial>) -> (Option<Chosen>, Vec<Problem>) {
    let mut chosen = None;
    let mut problems = Vec::new();
    for (origin, extension, result) in trials.into_iter().map(Trial::into_parts) {
        match result {
            Ok(loaded) => chosen = chosen.or(Some((origin, loaded))),
            Err(error) => problems.push(
                Problem::new(
                    Kind::Module,
                    name.as_str(),
                    format!("{extension} script: {error}"),
                )
                .in_file(origin.path().map(Path::to_path_buf)),
            ),
        }
    }
    (chosen, problems)
}

/// Runs `init()` of `loaded`, read from `origin`, and returns the sheets it declares.
fn init(
    mut loaded: Box<dyn AnyModulePort>,
    configs: (&ModuleConfig, &Config),
    origin: &AssetOrigin,
) -> Result<Vec<StyleSheetName>, Problem> {
    let (module, config) = configs;
    loaded.init(module, config).map_err(|error| {
        Problem::new(Kind::Module, module.name().as_str(), error.to_string())
            .in_file(origin.path().map(Path::to_path_buf))
    })?;
    Ok(loaded.styles().to_vec())
}
