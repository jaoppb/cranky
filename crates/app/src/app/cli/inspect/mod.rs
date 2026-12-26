//! The read-only commands that show what the bar would load: `module list`, `style list`,
//! `lib list`, `image list` and `config paths`. They read the files and the environment, never start Wayland or D-Bus, and
//! return their output as text, which the caller writes to stdout.
//!
//! Which copy of a module, library, style sheet or image is in use comes from [`cranky_assets`], the
//! code the loaders run, so the lists cannot disagree with the bar.

mod list;
mod paths;

use super::{Cli, CliError};
use cranky_env::domain::AppEnvironment;
pub(super) use list::table;
pub(super) use paths::PathOrigins;

/// How a command prints its result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Format {
    /// A table for a person; its layout is not stable.
    Text,
    /// A JSON document for scripts, whose keys are stable.
    Json,
}

/// The read-only commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Inspect {
    /// `cranky module list`.
    ModuleList(Format),
    /// `cranky style list`.
    StyleList(Format),
    /// `cranky lib list`.
    LibList(Format),
    /// `cranky image list`.
    ImageList(Format),
    /// `cranky config paths`.
    ConfigPaths(Format),
}

/// The rule that picked a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    /// A command line option.
    Flag,
    /// A `CRANKY_*` environment variable.
    Env,
    /// The XDG base directory variable.
    Xdg,
    /// The built-in default.
    Default,
    /// Derived from the instance name, under the state home.
    Instance,
}

impl Origin {
    /// The word JSON and text output use for the rule.
    const fn word(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Env => "env",
            Self::Xdg => "xdg",
            Self::Default => "default",
            Self::Instance => "instance",
        }
    }
}

/// Runs `inspect` against `env`, which `cli` adjusts, and returns what it prints.
///
/// A missing `--assets-dir` is not an error here: the loaders skip a directory they cannot read,
/// so the listing does too, and `config paths` reports the path as missing.
///
/// # Errors
///
/// Returns a [`CliError`] when a relative path cannot be made absolute.
pub(super) fn render(cli: &Cli, env: AppEnvironment, inspect: Inspect) -> Result<String, CliError> {
    let env = cli.apply_lenient(env)?;
    Ok(match inspect {
        Inspect::ModuleList(format) => list::modules(&env, format),
        Inspect::StyleList(format) => list::styles(&env, format),
        Inspect::LibList(format) => list::libraries(&env, format),
        Inspect::ImageList(format) => list::images(&env, format),
        Inspect::ConfigPaths(format) => paths::render(&env, &cli.path_origins()?, format),
    })
}

#[cfg(test)]
mod tests;
