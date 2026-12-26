//! `module eject`, `style eject`, `lib eject`, `image eject` and `config eject`: copy the builtins into the user's
//! configuration directory as a starting point for customising them.
//!
//! The copy is the one the bar would run without the user's override (the assets directory, else
//! the binary), taken through [`cranky_assets`]. Nothing is written when any name is
//! unknown or any target exists without `--force`, so a command either does all of its job or
//! none of it. The commands need no Wayland session and no running bar.

mod args;
mod error;
mod plan;

use super::Cli;
pub(super) use args::{
    config_command, image_command, lib_command, module_command, parse_config, parse_image,
    parse_lib, parse_module, parse_style, style_command,
};
use cranky_env::domain::AppEnvironment;
pub(in crate::app) use error::EjectError;
use plan::File;

/// Whether an existing file may be replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Overwrite {
    /// An existing file stops the command; the default.
    Refuse,
    /// An existing file is replaced (`--force`).
    Allow,
}

/// Which builtins to eject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) enum Selection {
    /// Every builtin (`--all`).
    All,
    /// The ones named, in the order given.
    Names(Vec<String>),
}

/// The script flavour of a module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Engine {
    /// A Lua script; the default, the first one the bar tries.
    Lua,
    /// A Rhai script.
    Rhai,
}

impl Engine {
    /// The file extension of the flavour.
    const fn extension(self) -> &'static str {
        match self {
            Self::Lua => "lua",
            Self::Rhai => "rhai",
        }
    }
}

/// Whether a module's style sheet is ejected with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Styles {
    /// Only the script; the default.
    Skip,
    /// The style sheet of the same name too (`--with-style`).
    Include,
}

/// The commands that copy builtins out of the binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) enum Eject {
    /// `cranky module eject`.
    Module {
        /// The modules to eject.
        selection: Selection,
        /// The script flavour.
        engine: Engine,
        /// Whether the style sheets come along.
        styles: Styles,
        /// Whether existing files are replaced.
        overwrite: Overwrite,
    },
    /// `cranky style eject`.
    Style {
        /// The style sheets to eject.
        selection: Selection,
        /// Whether existing files are replaced.
        overwrite: Overwrite,
    },
    /// `cranky lib eject`.
    Lib {
        /// The libraries to eject.
        selection: Selection,
        /// The script flavour.
        engine: Engine,
        /// Whether existing files are replaced.
        overwrite: Overwrite,
    },
    /// `cranky image eject`.
    Image {
        /// The images to eject.
        selection: Selection,
        /// Whether existing files are replaced.
        overwrite: Overwrite,
    },
    /// `cranky config eject`.
    Config {
        /// Whether an existing file is replaced.
        overwrite: Overwrite,
    },
}

/// Runs `eject` against `env`, which `cli` adjusts, and returns what it prints: the path of each
/// file written, one per line.
///
/// # Errors
///
/// Returns an [`EjectError`] when a name is unknown, a target exists without `--force`, or a file
/// cannot be written.
pub(super) fn run(cli: &Cli, env: AppEnvironment, eject: &Eject) -> Result<String, EjectError> {
    let env = cli.apply(env)?;
    let files = plan::build(&env, eject)?;
    files.iter().try_for_each(File::write)?;
    Ok(files.iter().map(File::line).collect())
}

#[cfg(test)]
mod tests;
