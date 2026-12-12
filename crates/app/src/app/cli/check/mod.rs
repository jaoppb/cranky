//! `config check`: validates the config, the modules it names and the style sheets they declare,
//! and reports every problem found rather than the first.
//!
//! It loads through the code the bar runs ([`cranky_assets`], the script engines, the
//! CSS parser), so what it accepts is what the bar accepts, and it never starts Wayland or
//! D-Bus. A config that cannot be loaded ends the check there, since the modules to load are
//! named by it. Modules the scripts embed at run time through `ui.module()` are not known
//! without rendering and are not checked.

mod modules;
mod report;
mod styles;

use super::{Cli, CliError};
use cranky_canvas::adapters::font::CosmicFontValidatorAdapter;
use cranky_config::adapters::{ConfigAdapter, ConfigAdapterError};
use cranky_config::domain::Config;
use cranky_env::domain::AppEnvironment;
pub(in crate::app) use report::Report;
use report::{Kind, Problem};

/// Checks the setup `env` describes, which `cli` adjusts, and returns what it found.
///
/// # Errors
///
/// Returns a [`CliError`] when a path option cannot be resolved or `--assets-dir` is not a
/// directory.
pub(super) fn run(cli: &Cli, env: AppEnvironment) -> Result<Report, CliError> {
    let env = cli.apply(env)?;
    Ok(Report::new(match load_config(&env) {
        Ok((config, mut problems)) => {
            problems.extend(check_setup(&config, &env));
            problems
        }
        Err(problems) => problems,
    }))
}

/// The configuration with one problem for each key it holds that the schema does not know (the
/// bar ignores those, but a typo is worth reporting), or the problems that stop it from
/// loading: one for each rule the bars break, one for anything else.
fn load_config(env: &AppEnvironment) -> Result<(Config, Vec<Problem>), Vec<Problem>> {
    let adapter = ConfigAdapter::new(CosmicFontValidatorAdapter::new(), env);
    let file = env.config_file();
    let problem = |message: String| {
        Problem::new(Kind::Config, "config", message).in_file(Some(file.path().to_path_buf()))
    };
    let (config, unknown) = adapter
        .load_with_unknown_keys()
        .map_err(|error| match error {
            ConfigAdapterError::InvalidBars { errors } => errors
                .iter()
                .map(|rule| problem(rule.to_string()))
                .collect(),
            other => vec![problem(other.to_string())],
        })?;
    let unknown = unknown
        .iter()
        .map(|key| problem(format!("unknown key `{key}`")))
        .collect();
    Ok((config, unknown))
}

/// The problems of the modules `config` names and of the sheets they declare.
fn check_setup(config: &Config, env: &AppEnvironment) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut declared = Vec::new();
    for module in modules::configured(config) {
        let outcome = modules::check(&module, config, env);
        problems.extend(outcome.problems);
        declared.push((module.name().as_str().to_owned(), outcome.styles));
    }
    problems.extend(styles::check(env, &styles::wanted(&declared)));
    problems
}

#[cfg(test)]
mod tests;
