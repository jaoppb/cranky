//! Why an eject command wrote nothing, or could not finish writing.

use crate::app::cli::CliError;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Why an eject command failed; every variant but [`EjectError::Write`] is raised before the first
/// file is written.
#[derive(Error, Debug)]
pub enum EjectError {
    /// A relative path cannot be made absolute, or the assets directory is not usable.
    #[error(transparent)]
    Cli(#[from] CliError),
    /// Some names are not builtins.
    #[error("Unknown {kind} {}; valid names: {}", .unknown.join(", "), .valid.join(", "))]
    Unknown {
        /// What the names were asked for: `module`, `style sheet`, `library` or `image`.
        kind: &'static str,
        /// The names that are not builtins.
        unknown: Vec<String>,
        /// Every name that can be ejected.
        valid: Vec<String>,
    },
    /// A name was listed as a builtin, but its file cannot be read, as when the assets directory
    /// has a directory or a file that is not UTF-8 under that name.
    #[error("Cannot read the builtin {0}")]
    Unreadable(String),
    /// `--with-style` was given for a module that has no style sheet of its name.
    #[error("The module {0} has no style sheet of the same name to eject with --with-style")]
    NoStyle(String),
    /// Some files exist and `--force` was not given.
    #[error("Refusing to overwrite {}; pass --force to replace them", paths(.0))]
    Exists(Vec<PathBuf>),
    /// A file or its directory could not be written.
    #[error("Cannot write {}: {source}", .path.display())]
    Write {
        /// The file being written.
        path: PathBuf,
        /// What the file system said.
        source: std::io::Error,
    },
}

/// The paths as a comma separated list.
fn paths(files: &[PathBuf]) -> String {
    files
        .iter()
        .map(|path| Path::display(path).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}
