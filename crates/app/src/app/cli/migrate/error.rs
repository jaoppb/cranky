//! Why `config migrate` printed nothing, or wrote nothing.

use crate::app::cli::CliError;
use std::path::PathBuf;
use thiserror::Error;

/// Why a migration failed; every variant but [`MigrateError::Write`] is raised before anything
/// is written.
#[derive(Error, Debug)]
pub enum MigrateError {
    /// A relative path cannot be made absolute.
    #[error(transparent)]
    Cli(#[from] CliError),
    /// The config file cannot be read.
    #[error("Cannot read {}: {source}", .path.display())]
    Read {
        /// The file being read.
        path: PathBuf,
        /// What the file system said.
        source: std::io::Error,
    },
    /// The file is not valid TOML.
    #[error("The config is not valid TOML: {0}")]
    NotToml(String),
    /// A table that must be a table is something else.
    #[error("`{0}` must be a table to be migrated")]
    NotATable(&'static str),
    /// The file has `[root]` beside `[bar.*]` or `[surface.*]`, so there is no telling which
    /// one wins.
    #[error("The config has both [root] and [bar.*] or [surface.*]: remove one before migrating")]
    RootWithBars,
    /// A popup table sets both `paint` and its removed name `embed`.
    #[error("{0} sets both `paint` and `embed`: remove `embed` before migrating")]
    PaintAndEmbed(String),
    /// The file does not load as it is, so there is nothing to compare the migration with.
    #[error("The config does not load, fix it before migrating: {0}")]
    Invalid(String),
    /// The migrated text does not resolve to the surfaces of the input.
    #[error(
        "The migrated config would not resolve to the same surfaces, so nothing was written: {0}"
    )]
    Mismatch(String),
    /// The backup exists and `--force` was not given.
    #[error("The backup {} exists; pass --force to replace it", .0.display())]
    BackupExists(PathBuf),
    /// A file or its directory could not be written.
    #[error("Cannot write {}: {source}", .path.display())]
    Write {
        /// The file being written.
        path: PathBuf,
        /// What the file system said.
        source: std::io::Error,
    },
}
