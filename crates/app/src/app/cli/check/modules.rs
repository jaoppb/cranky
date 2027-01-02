//! The modules `config check` loads, and the problems with their scripts.

use super::report::{Kind, Problem};
use crate::app::builtins::{BuiltinModules, Trial};
use crate::app::deprecations::deprecation_of;
use crate::app::registry::bar_modules;
use cranky_assets::AssetOrigin;
use cranky_config::domain::accepts_output;
use cranky_config::domain::{BarConfig, Config, ModuleConfig};
use cranky_env::domain::AppEnvironment;
use cranky_events::signals::SignalKind;
use cranky_module_runtime::ports::{AnyModulePort, BarView, InitContext};
use cranky_primitives::{ContentVariant, ModuleKey};
use cranky_render::styling::domain::StyleSheetName;
use std::path::Path;

/// The script the bar would use for a module, with the place it was read from.
type Chosen = (AssetOrigin, Box<dyn AnyModulePort>);

/// What loading one module gave: its problems, and what its `metadata()` declares.
#[derive(Default)]
pub(super) struct Outcome {
    pub(super) problems: Vec<Problem>,
    pub(super) declared: Declared,
}

/// The sheets and the signals a module's `metadata()` declares.
#[derive(Default)]
pub(super) struct Declared {
    pub(super) styles: Vec<StyleSheetName>,
    /// The sheets the libraries it imported declare, each with the library's name.
    pub(super) brought: Vec<(String, StyleSheetName)>,
    pub(super) signals: Vec<SignalKind>,
    /// What the module uses that is deprecated.
    pub(super) deprecation: Option<String>,
}

impl Outcome {
    fn failed(problem: Problem) -> Self {
        Self {
            problems: vec![problem],
            declared: Declared::default(),
        }
    }
}

/// A module to load, with the name its problems are reported under.
pub(super) struct Placed {
    module: ModuleConfig,
    subject: String,
}

impl Placed {
    /// The module's bare name when a bar without its content rules places it, or none does;
    /// otherwise its key in the first content variant that places it, as `main[2]/clock`.
    pub(super) fn subject(&self) -> &str {
        &self.subject
    }

    fn bare(module: ModuleConfig) -> Self {
        let subject = module.name().as_str().to_owned();
        Self { module, subject }
    }

    fn in_variant(module: ModuleConfig, bar: &BarConfig, variant: &ContentVariant) -> Self {
        if *variant == ContentVariant::none() {
            return Self::bare(module);
        }
        let key = ModuleKey::new(bar.name().clone(), module.name().clone(), None)
            .in_variant(variant.clone());
        Self {
            subject: key.to_string(),
            module,
        }
    }

    /// Whether the subject is the bare name.
    fn is_bare(&self) -> bool {
        self.subject == self.module.name().as_str()
    }
}

/// The modules every bar loads, each bar's root first, then the enabled `[modules.*]` entries no
/// bar places, by name, so that a script that only waits to be embedded is checked too; a module
/// two bars load the same way is listed once. `outputs`, the connected ones when they were read,
/// add the content each of them runs.
pub(super) fn configured(config: &Config, outputs: Option<&[String]>) -> Vec<Placed> {
    let mut placed: Vec<Placed> = Vec::new();
    for bar in config.bars().iter() {
        for variant in checked_variants(bar, outputs.unwrap_or_default()) {
            let (root, children) = bar_modules(config, &bar.in_variant(&variant));
            std::iter::once(root)
                .chain(children)
                .for_each(|module| place(&mut placed, Placed::in_variant(module, bar, &variant)));
        }
    }
    let unplaced = unplaced(config, &placed);
    placed.extend(unplaced);
    placed
}

/// The enabled `[modules.*]` entries whose name is not among `placed`, by name.
fn unplaced(config: &Config, placed: &[Placed]) -> Vec<Placed> {
    let mut unplaced: Vec<&ModuleConfig> = config
        .modules()
        .modules()
        .values()
        .filter(|module| module.is_enabled())
        .filter(|module| {
            placed
                .iter()
                .all(|placed| placed.module.name() != module.name())
        })
        .collect();
    unplaced.sort_by(|left, right| left.name().as_str().cmp(right.name().as_str()));
    unplaced.into_iter().cloned().map(Placed::bare).collect()
}

/// The contents of `bar` to check: the bar unruled, each of its content rules alone, all of them
/// together and what each of the `outputs` it accepts runs; a content listed twice loads nothing
/// more.
fn checked_variants(bar: &BarConfig, outputs: &[String]) -> Vec<ContentVariant> {
    let positions: Vec<usize> = bar
        .rules()
        .iter()
        .enumerate()
        .filter(|(_, rule)| rule.is_content())
        .map(|(position, _)| position)
        .collect();
    let alone = positions.iter().map(|position| vec![*position]);
    let connected = outputs
        .iter()
        .filter(|output| accepts_output(bar.monitors(), output))
        .map(|output| bar.content_variant(output));
    std::iter::once(Vec::new())
        .chain(alone)
        .chain(std::iter::once(positions.clone()))
        .map(ContentVariant::new)
        .chain(connected)
        .collect()
}

/// Adds `candidate` to `placed` unless an equal module is already there, which then takes the
/// bare name if `candidate` has it.
fn place(placed: &mut Vec<Placed>, candidate: Placed) {
    let Some(known) = placed
        .iter_mut()
        .find(|known| known.module == candidate.module)
    else {
        placed.push(candidate);
        return;
    };
    if candidate.is_bare() {
        known.subject = candidate.subject;
    }
}

/// Loads the scripts of `placed` as the bar does, and reports each one that fails, whether or
/// not a later one loads, then runs `init()` of the one the bar would use.
pub(super) fn check(placed: &Placed, config: &Config, env: &AppEnvironment) -> Outcome {
    let trials = match trials_of(placed, (config, env)) {
        Ok(trials) => trials,
        Err(problem) => return Outcome::failed(problem),
    };
    let (chosen, mut problems) = sort_trials(placed.subject(), trials);
    let mut declared = Declared::default();
    if let Some((origin, loaded)) = chosen {
        match init(loaded, (placed, config), &origin) {
            Ok(said) => declared = said,
            Err(problem) => problems.push(problem),
        }
    }
    Outcome { problems, declared }
}

/// Every script of `placed` the bar would try, or the problem that there is none to try.
fn trials_of(placed: &Placed, setup: (&Config, &AppEnvironment)) -> Result<Vec<Trial>, Problem> {
    let (config, env) = setup;
    let module = &placed.module;
    let name = placed.subject();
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
fn sort_trials(subject: &str, trials: Vec<Trial>) -> (Option<Chosen>, Vec<Problem>) {
    let mut chosen = None;
    let mut problems = Vec::new();
    for (origin, extension, result) in trials.into_iter().map(Trial::into_parts) {
        match result {
            Ok(loaded) => chosen = chosen.or(Some((origin, loaded))),
            Err(error) => problems.push(
                Problem::new(
                    Kind::Module,
                    subject,
                    format!("{extension} script: {error}"),
                )
                .in_file(origin.path().map(Path::to_path_buf)),
            ),
        }
    }
    (chosen, problems)
}

/// Runs `init()` of `loaded`, read from `origin`, and returns what it declares.
fn init(
    mut loaded: Box<dyn AnyModulePort>,
    configs: (&Placed, &Config),
    origin: &AssetOrigin,
) -> Result<Declared, Problem> {
    let (placed, config) = configs;
    let bar = BarView::in_config(config, config.bars().running().name());
    loaded
        .init(&placed.module, &InitContext::new(config, &bar))
        .map_err(|error| {
            Problem::new(Kind::Module, placed.subject(), error.to_string())
                .in_file(origin.path().map(Path::to_path_buf))
        })?;
    Ok(Declared {
        styles: loaded.styles().to_vec(),
        brought: loaded.library_record().declared(),
        signals: loaded.subscriptions().to_vec(),
        deprecation: deprecation_of(loaded.as_ref(), &placed.module),
    })
}
