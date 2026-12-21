//! The modules `config check` loads, and the problems with their scripts.

use super::report::{Kind, Problem};
use crate::app::builtins::{BuiltinModules, Trial};
use crate::app::registry::bar_modules;
use cranky_assets::AssetOrigin;
use cranky_config::domain::{BarConfig, Config, ModuleConfig};
use cranky_env::domain::AppEnvironment;
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext};
use cranky_primitives::{ContentVariant, ModuleName};
use cranky_render::styling::domain::StyleSheetName;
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

/// The modules every bar loads, each bar's root first, then the enabled `[modules.*]` entries no
/// bar places, by name, so that a script that only waits to be embedded is checked too; a module
/// two bars load the same way is listed once.
pub(super) fn configured(config: &Config) -> Vec<ModuleConfig> {
    let mut modules: Vec<ModuleConfig> = Vec::new();
    for bar in config.bars().iter() {
        for variant in checked_variants(bar) {
            let (root, children) = bar_modules(config, &bar.in_variant(&variant));
            extend_unique(&mut modules, std::iter::once(root).chain(children));
        }
    }
    let mut unplaced: Vec<&ModuleConfig> = config
        .modules()
        .modules()
        .values()
        .filter(|module| module.is_enabled())
        .filter(|module| modules.iter().all(|placed| placed.name() != module.name()))
        .collect();
    unplaced.sort_by(|left, right| left.name().as_str().cmp(right.name().as_str()));
    modules.extend(unplaced.into_iter().cloned());
    modules
}

/// The contents of `bar` to check: the bar unruled, each of its content rules alone and all of
/// them together; just the bar when it has no content rule.
fn checked_variants(bar: &BarConfig) -> Vec<ContentVariant> {
    let positions: Vec<usize> = bar
        .rules()
        .iter()
        .enumerate()
        .filter(|(_, rule)| rule.is_content())
        .map(|(position, _)| position)
        .collect();
    let alone = positions.iter().map(|position| vec![*position]);
    std::iter::once(Vec::new())
        .chain(alone)
        .chain(std::iter::once(positions.clone()))
        .map(ContentVariant::new)
        .collect()
}

/// Adds each of `candidates` to `modules` unless an equal module is already there.
fn extend_unique(modules: &mut Vec<ModuleConfig>, candidates: impl Iterator<Item = ModuleConfig>) {
    for candidate in candidates {
        if !modules.contains(&candidate) {
            modules.push(candidate);
        }
    }
}

/// Loads the scripts of `module` as the bar does, and reports each one that fails, whether or
/// not a later one loads, then runs `init()` of the one the bar would use.
pub(super) fn check(module: &ModuleConfig, config: &Config, env: &AppEnvironment) -> Outcome {
    let trials = match trials_of(module, (config, env)) {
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
fn trials_of(
    module: &ModuleConfig,
    setup: (&Config, &AppEnvironment),
) -> Result<Vec<Trial>, Problem> {
    let (config, env) = setup;
    let name = module.name().as_str();
    let trials =
        BuiltinModules::trial_loads(module.name(), module.engine(), (env, config.resolution()))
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
    let bar = BarView::in_config(config, config.bars().running().name());
    loaded
        .init(module, &InitContext::new(config, &bar))
        .map_err(|error| {
            Problem::new(Kind::Module, module.name().as_str(), error.to_string())
                .in_file(origin.path().map(Path::to_path_buf))
        })?;
    Ok(loaded.styles().to_vec())
}
