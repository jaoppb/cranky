//! `config migrate`: rewrites the `[bar.<name>]` tables of the config file, and the removed
//! `[root]`, as `[surface.<name>]`, and the old names (the popup's `embed`, `click_other_bar`,
//! the `bar` option of `drawer_toggle`) as the new ones, keeping comments and the order of keys.
//!
//! The command reads the file `--config` or `CRANKY_CONFIG` names, needs no Wayland session and no
//! running bar, and prints the migrated text, or with `--write` saves a backup and replaces the
//! file. Nothing is written unless the migrated text resolves to the surfaces the original does.

mod args;
mod compare;
mod entries;
mod error;
mod placement;
mod popup;
mod renames;
mod rewrite;
mod surfaces;
mod verify;
mod write;

use super::Cli;
use super::aside::NOTHING_TO_MIGRATE;
use super::eject::Overwrite;
use cranky_env::domain::AppEnvironment;
pub(in crate::app) use error::MigrateError;
use std::path::Path;

pub(super) use args::{NAME, migrate_command, parse_migrate};

/// The line that says there was nothing to do.
const NOTHING_NOTE: &str =
    "nothing to migrate: the config has no [root], [bar.*] or other old name";

/// What `config migrate` does with the migrated text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Migrate {
    /// Prints it on stdout; the default.
    Print,
    /// Replaces the config file with it after a backup (`--write`); the backup may replace an
    /// older one with `--force`.
    Write(Overwrite),
}

/// What a migration has to say: the text for stdout, the lines for stderr.
#[derive(Debug, Default)]
pub(in crate::app) struct Outcome {
    stdout: String,
    stderr: Vec<String>,
    remarks: &'static [&'static str],
}

impl Outcome {
    /// The remarks that may follow the notes; none unless there was nothing to migrate.
    pub(in crate::app) const fn remarks(&self) -> &'static [&'static str] {
        self.remarks
    }

    /// What goes to stdout.
    pub(in crate::app) fn stdout(&self) -> &str {
        &self.stdout
    }

    /// What goes to stderr: the notes and the paths written, one line each.
    pub(in crate::app) fn stderr(&self) -> String {
        self.stderr.iter().fold(String::new(), |mut lines, line| {
            lines.push_str(line);
            lines.push('\n');
            lines
        })
    }
}

/// Runs `migrate` against `env`, which `cli` adjusts.
///
/// # Errors
///
/// Returns a [`MigrateError`] for a file that cannot be read, is not TOML, has `[root]` and
/// `[bar.*]` together, sets `paint` and `embed` in one popup table, or does not migrate to the
/// same config, and for a write the file system
/// refuses; nothing is changed then.
pub(super) fn run(
    cli: &Cli,
    env: AppEnvironment,
    migrate: Migrate,
) -> Result<Outcome, MigrateError> {
    let env = cli.apply(env)?;
    let config = env.config_file();
    let original = read(config.path())?;
    let Some(migration) = rewrite::rewrite(&original)? else {
        return Ok(unchanged(migrate, original, NOTHING_NOTE.to_owned()));
    };
    verify::same_config(&original, migration.text())?;
    match migrate {
        Migrate::Print => Ok(Outcome {
            stdout: migration.text().to_owned(),
            stderr: migration.notes().to_vec(),
            remarks: &[],
        }),
        Migrate::Write(overwrite) => {
            let replacement = write::Replacement::new(config.path(), &original, migration.text());
            let mut stderr = migration.notes().to_vec();
            stderr.extend(write::replace(replacement, overwrite)?.lines());
            Ok(Outcome {
                stdout: String::new(),
                stderr,
                remarks: &[],
            })
        }
    }
}

/// The outcome of a file with nothing to migrate: the file as it is on stdout when printing,
/// and `note` on stderr.
fn unchanged(migrate: Migrate, original: String, note: String) -> Outcome {
    let stdout = match migrate {
        Migrate::Print => original,
        Migrate::Write(_) => String::new(),
    };
    Outcome {
        stdout,
        stderr: vec![note],
        remarks: &NOTHING_TO_MIGRATE,
    }
}

/// The text of the file at `path`.
fn read(path: &Path) -> Result<String, MigrateError> {
    std::fs::read_to_string(path).map_err(|source| MigrateError::Read {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests;
