//! `config check`: validates the config, the modules it names and the style sheets they declare,
//! and reports every problem found rather than the first.
//!
//! It loads through the code the bar runs ([`cranky_assets`], the script engines, the
//! CSS parser), so what it accepts is what the bar accepts. It needs no Wayland session and no
//! D-Bus; when there is a Wayland display it also reads the names of the connected outputs, to
//! load the content each of them runs. A config that cannot be loaded ends the check there, since the modules to load are
//! named by it. Modules the scripts embed at run time through `ui.module()` are not known
//! without rendering and are not checked.

mod modules;
mod outputs;
mod report;
mod styles;

use super::{Cli, CliError};
use cranky_canvas::adapters::font::CosmicFontValidatorAdapter;
use cranky_config::adapters::{ConfigAdapter, ConfigAdapterError, deprecation};
use cranky_config::domain::{BarConfig, Config};
use cranky_env::domain::AppEnvironment;
use cranky_wayland::outputs::connected_output_names;
use outputs::Outputs;
pub(in crate::app) use report::Report;
use report::{Kind, Problem};

/// Checks the setup `env` describes, which `cli` adjusts, and returns what it found.
///
/// # Errors
///
/// Returns a [`CliError`] when a path option cannot be resolved or `--assets-dir` is not a
/// directory.
pub(super) fn run(cli: &Cli, env: AppEnvironment) -> Result<Report, CliError> {
    run_reading(cli, env, || {
        outputs::read(connected_output_names, outputs::WAIT)
    })
}

/// [`run`] with the connected outputs taken from `read`.
fn run_reading(
    cli: &Cli,
    env: AppEnvironment,
    read: impl FnOnce() -> Outputs,
) -> Result<Report, CliError> {
    let env = cli.apply(env)?;
    let outputs = read();
    Ok(match load_config(&env) {
        Ok((config, mut problems)) => {
            problems.extend(check_setup(&config, &env, outputs.names()));
            Report::new(problems).with_notes(notes_of(&config, &outputs))
        }
        Err(problems) => Report::new(problems),
    }
    .with_outputs(outputs.names().map(<[String]>::to_vec)))
}

/// What the report says besides its problems: each deprecated `[bar.<name>]`, then the
/// outputs that were not read.
fn notes_of(config: &Config, outputs: &Outputs) -> Vec<String> {
    let deprecated = config.bars().deprecated().iter();
    deprecated
        .map(|name| deprecation(std::slice::from_ref(name)))
        .chain(note_of(config, outputs))
        .collect()
}

/// The line saying the outputs were not read, when that leaves a content of a bar unchecked.
fn note_of(config: &Config, outputs: &Outputs) -> Option<String> {
    let Outputs::NotRead(reason) = outputs else {
        return None;
    };
    let ruled = config.bars().iter().any(BarConfig::has_content_rules);
    ruled.then(|| {
        format!("outputs not read ({reason}); checked each content rule alone and all together")
    })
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
fn check_setup(config: &Config, env: &AppEnvironment, outputs: Option<&[String]>) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut declared = Vec::new();
    for placed in modules::configured(config, outputs) {
        let outcome = modules::check(&placed, config, env);
        problems.extend(outcome.problems);
        declared.push((placed.subject().to_owned(), outcome.styles));
    }
    problems.extend(styles::check(env, &styles::wanted(&declared)));
    problems
}

#[cfg(test)]
mod tests;
