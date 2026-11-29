//! `config check`: validates the config, the modules it names and the style sheets they declare,
//! and reports every problem found rather than the first.
//!
//! It loads through the code the bar runs ([`crate::shared::assets`], the script engines, the
//! CSS parser), so what it accepts is what the bar accepts, and it never starts Wayland or
//! D-Bus. A config that cannot be loaded ends the check there, since the modules to load are
//! named by it. Modules the scripts embed at run time through `ui.module()` are not known
//! without rendering and are not checked.

mod modules;
mod report;
mod styles;

use super::{Cli, CliError};
use crate::shared::config::adapters::ConfigAdapter;
use crate::shared::config::domain::Config;
use crate::shared::env::domain::AppEnvironment;
use crate::shared::rendering::adapters::font::CosmicFontValidatorAdapter;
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
        Ok(config) => check_setup(&config, &env),
        Err(problem) => vec![problem],
    }))
}

/// The configuration, or the problem that stops it from loading.
fn load_config(env: &AppEnvironment) -> Result<Config, Problem> {
    let adapter = ConfigAdapter::new(CosmicFontValidatorAdapter::new(), env);
    let file = env.config_file();
    adapter.load_initial().map_err(|error| {
        Problem::new(
            Kind::Config,
            file.path().display().to_string(),
            error.to_string(),
        )
        .in_file(Some(file.path().to_path_buf()))
    })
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
