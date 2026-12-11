//! Replacing the config file safely: the running bar reloads on any change of the file, and an
//! empty file is a valid config, so the new text is never written in place.
//!
//! The text goes to a temporary file beside the target, is synced and renamed over it, so a
//! reader sees the old file or the new one. A backup of the old text is made first with
//! create-new semantics, and nothing is written when the target cannot be.

use super::error::MigrateError;
use crate::app::cli::eject::Overwrite;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Where a write put its files.
#[derive(Debug)]
pub(super) struct Written {
    target: PathBuf,
    backup: PathBuf,
}

impl Written {
    /// The lines that say what was written: the file, with a symlink resolved, and the backup of
    /// the text it held before.
    pub(super) fn lines(&self) -> [String; 2] {
        [
            format!("migrated {}", self.target.display()),
            format!("backup {}", self.backup.display()),
        ]
    }
}

/// The error of an operation on `path`.
fn failed(path: &Path) -> impl FnOnce(std::io::Error) -> MigrateError {
    let path = path.to_path_buf();
    move |source| MigrateError::Write { path, source }
}

/// `path` with `suffix` added to its file name.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// A config file and what it holds now and should hold.
#[derive(Debug, Clone, Copy)]
pub(super) struct Replacement<'text> {
    config: &'text Path,
    original: &'text str,
    migrated: &'text str,
}

impl<'text> Replacement<'text> {
    /// The replacement of the file `config` names, which holds `original`, by `migrated`.
    pub(super) const fn new(
        config: &'text Path,
        original: &'text str,
        migrated: &'text str,
    ) -> Self {
        Self {
            config,
            original,
            migrated,
        }
    }
}

/// Rewrites the file the replacement names, or the file a symlink there points to, after saving
/// the original text as `<file>.bak`.
///
/// # Errors
///
/// Returns [`MigrateError::BackupExists`] for a backup that exists without
/// [`Overwrite::Allow`], and [`MigrateError::Write`] for anything the file system refuses; the
/// original file is intact then.
pub(super) fn replace(
    replacement: Replacement<'_>,
    overwrite: Overwrite,
) -> Result<Written, MigrateError> {
    let Replacement {
        config,
        original,
        migrated,
    } = replacement;
    let target = std::fs::canonicalize(config).map_err(failed(config))?;
    OpenOptions::new()
        .write(true)
        .open(&target)
        .map_err(failed(&target))?;
    let staged = beside(&target, ".migrating");
    stage(&staged, &target, migrated)?;
    let backup = beside(&target, ".bak");
    let outcome = save_backup(&backup, original, overwrite)
        .and_then(|()| std::fs::rename(&staged, &target).map_err(failed(&target)));
    if outcome.is_err() {
        drop(std::fs::remove_file(&staged));
    }
    outcome.map(|()| Written { target, backup })
}

/// Writes `text` to the new file `staged`, with the permissions of `target`, and syncs it.
fn stage(staged: &Path, target: &Path, text: &str) -> Result<(), MigrateError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(staged)
        .map_err(failed(staged))?;
    let outcome = fill(&mut file, target, text).map_err(failed(staged));
    if outcome.is_err() {
        drop(std::fs::remove_file(staged));
    }
    outcome
}

/// Writes `text` to `file`, gives it the permissions of `target` and syncs it.
fn fill(file: &mut File, target: &Path, text: &str) -> std::io::Result<()> {
    file.write_all(text.as_bytes())?;
    file.set_permissions(std::fs::metadata(target)?.permissions())?;
    file.sync_all()
}

/// Saves `original` as `backup`, which must not exist unless `overwrite` allows it.
fn save_backup(backup: &Path, original: &str, overwrite: Overwrite) -> Result<(), MigrateError> {
    let mut options = OpenOptions::new();
    options.write(true);
    match overwrite {
        Overwrite::Refuse => options.create_new(true),
        Overwrite::Allow => options.create(true).truncate(true),
    };
    let mut file = options.open(backup).map_err(|source| match source.kind() {
        std::io::ErrorKind::AlreadyExists => MigrateError::BackupExists(backup.to_path_buf()),
        _ => MigrateError::Write {
            path: backup.to_path_buf(),
            source,
        },
    })?;
    file.write_all(original.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(failed(backup))
}
