//! The file side of the recorder: opening the day's file, repairing its last line and appending.
//!
//! Plain `std::fs`, blocking: the task calls it from `spawn_blocking`, never on the bar's thread.
use cranky_time::UtcDate;
use rustix::fs::OFlags;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Why a line could not be written.
#[derive(Debug, thiserror::Error)]
pub(super) enum FileError {
    /// The file could not be opened or created; a symlink at its name gives this too.
    #[error("cannot open {path}: {source}")]
    Open { path: PathBuf, source: io::Error },
    /// The name is taken by a directory, a FIFO or another thing that is not a regular file.
    #[error("{0} is not a regular file")]
    NotRegular(PathBuf),
    /// The file could not be inspected or written.
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    /// The file took fewer bytes than the line.
    #[error("{0} took only part of a line")]
    Short(PathBuf),
    /// A line could not be turned into JSON.
    #[error("cannot encode a line: {0}")]
    Encode(#[from] serde_json::Error),
}

/// What a daily file's name starts with, before its `YYYY-MM-DD`.
pub(super) const NAME_START: &str = "stats-";
/// What a daily file's name ends with, after its `YYYY-MM-DD`.
pub(super) const NAME_END: &str = ".jsonl";

/// The name of the file of the day `date` (`YYYY-MM-DD`) in the state directory.
pub(super) fn day_file_name(date: impl std::fmt::Display) -> String {
    format!("{NAME_START}{date}{NAME_END}")
}

/// Appends `lines`, each one `write`, to the file of `date` in `directory`, created with mode
/// 0600 when it is missing. A last line left without its newline is ended first.
///
/// # Errors
///
/// A [`FileError`] when the file cannot be opened, is not a regular file, or takes less than a
/// whole line; the lines after the failed one are not tried.
pub(super) fn append(directory: &Path, date: UtcDate, lines: &[String]) -> Result<(), FileError> {
    let path = directory.join(day_file_name(date));
    let file = open_regular(&path)?;
    end_open_line(&file, &path)?;
    lines
        .iter()
        .try_for_each(|text| write_whole(&file, &path, text.as_bytes()))
}

/// Opens `path` for reading and appending without following a symlink and without blocking on a
/// FIFO (opened read-write it would not hang, but it is refused all the same), and refuses what
/// is not a regular file.
fn open_regular(path: &Path) -> Result<File, FileError> {
    let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits();
    let file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(i32::from_ne_bytes(flags.to_ne_bytes()))
        .open(path)
        .map_err(|source| FileError::Open {
            path: path.to_path_buf(),
            source,
        })?;
    let metadata = file.metadata().map_err(|source| FileError::Write {
        path: path.to_path_buf(),
        source,
    })?;
    if metadata.is_file() {
        Ok(file)
    } else {
        Err(FileError::NotRegular(path.to_path_buf()))
    }
}

/// Writes a newline when `file` is not empty and does not end in one, as after a crash that cut a
/// line, so the next line stands on its own.
fn end_open_line(file: &File, path: &Path) -> Result<(), FileError> {
    let write_error = |source| FileError::Write {
        path: path.to_path_buf(),
        source,
    };
    let length = file.metadata().map_err(write_error)?.len();
    if length == 0 {
        return Ok(());
    }
    let mut last = [0_u8; 1];
    let read = file
        .read_at(&mut last, length.saturating_sub(1))
        .map_err(write_error)?;
    if read == 1 && last != *b"\n" {
        write_whole(file, path, b"\n")?;
    }
    Ok(())
}

/// Writes `bytes` with one `write` call, which must take all of them.
fn write_whole(mut file: &File, path: &Path, bytes: &[u8]) -> Result<(), FileError> {
    let written = file.write(bytes).map_err(|source| FileError::Write {
        path: path.to_path_buf(),
        source,
    })?;
    if written == bytes.len() {
        Ok(())
    } else {
        Err(FileError::Short(path.to_path_buf()))
    }
}
