//! The files of the owners: reading one, replacing one, deleting them.
use super::owner::OwnerFile;
use crate::domain::{Document, FileFault, MAX_FILE_BYTES, OwnerName};
use cranky_fs::PrivateDirError;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// The mode of a file: only the user reads it.
const FILE_MODE: u32 = 0o600;

/// The files one owner may have in the folder.
#[derive(Debug, Clone)]
pub(super) struct Paths {
    pub(super) data: PathBuf,
    pub(super) bad: PathBuf,
    pub(super) temporary: PathBuf,
}

impl Paths {
    pub(super) fn for_owner(folder: &Path, owner: &OwnerName) -> Self {
        let named = |suffix: &str| folder.join(format!("{}.json{suffix}", owner.as_str()));
        Self {
            data: named(""),
            bad: named(".bad"),
            temporary: named(".tmp"),
        }
    }
}

/// Whether a call changed the disk, which is what shows it works again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Disk {
    Touched,
    Untouched,
}

impl Disk {
    /// What two calls did between them.
    pub(super) const fn and(self, other: Self) -> Self {
        match self {
            Self::Touched => self,
            Self::Untouched => other,
        }
    }
}

/// Why a file was not written or deleted.
#[derive(Debug, thiserror::Error)]
pub(super) enum DiskError {
    #[error(transparent)]
    Folder(#[from] PrivateDirError),
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("cannot delete {path}: {source}")]
    Delete { path: PathBuf, source: io::Error },
}

/// Why a file that is there cannot be used.
#[derive(Debug, thiserror::Error)]
enum BadFile {
    #[error("cannot be read: {0}")]
    Unreadable(#[from] io::Error),
    #[error("not a regular file")]
    NotAFile,
    #[error("larger than {MAX_FILE_BYTES} bytes")]
    TooLarge,
    #[error(transparent)]
    Content(#[from] FileFault),
}

/// What the file of `owner` holds. No file is an empty owner; a bad one is too, and is renamed
/// to `.bad` with a warning.
pub(super) fn load(folder: &Path, owner: &OwnerName) -> OwnerFile {
    let paths = Paths::for_owner(folder, owner);
    let document = read(&paths.data).unwrap_or_else(|fault| {
        set_aside(&paths, &fault);
        Document::default()
    });
    OwnerFile::new(paths, document)
}

fn read(path: &Path) -> Result<Document, BadFile> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if is_missing(&error) => return Ok(Document::default()),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() {
        return Err(BadFile::NotAFile);
    }
    // Before the file is opened, so one over the limit is never read.
    if metadata.len() > MAX_FILE_BYTES {
        return Err(BadFile::TooLarge);
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_FILE_BYTES)
        .read_to_end(&mut bytes)?;
    Ok(Document::decode(&bytes)?)
}

/// Whether `error` says there is no file there, also because `data` is not a folder.
pub(super) fn is_missing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

fn set_aside(paths: &Paths, fault: &BadFile) {
    let renamed = fs::rename(&paths.data, &paths.bad);
    log_bad_file(&paths.data, fault, renamed.err());
}

/// Logs that the file at `path` is not used and why, at warn level: renamed to `.bad`, or left in
/// place when `kept` says the rename failed.
///
/// Out of line to keep its caller under `cognitive_complexity`.
fn log_bad_file(path: &Path, fault: &BadFile, kept: Option<io::Error>) {
    let fate = kept.map_or_else(
        || "it is kept as .bad".to_string(),
        |error| format!("it could not be renamed ({error}) and the next write replaces it"),
    );
    tracing::warn!(
        "Saved data {} is not used, {fault}; {fate}.",
        path.display()
    );
}

/// Replaces the file with `bytes`, through a synced temporary file renamed over it.
pub(super) fn replace(paths: &Paths, bytes: &[u8]) -> Result<Disk, DiskError> {
    if let Some(folder) = paths.data.parent() {
        cranky_fs::ensure_private(folder)?;
    }
    // A leftover keeps its own mode, so it goes first and the new one is created private.
    remove(&paths.temporary)?;
    write_new(&paths.temporary, bytes)
        .and_then(|()| fs::rename(&paths.temporary, &paths.data))
        .map_err(|source| DiskError::Write {
            path: paths.data.clone(),
            source,
        })?;
    Ok(Disk::Touched)
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_MODE)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Deletes the file at `path`; one that is not there is no error.
pub(super) fn remove(path: &Path) -> Result<Disk, DiskError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(Disk::Touched),
        Err(error) if is_missing(&error) => Ok(Disk::Untouched),
        Err(source) => Err(DiskError::Delete {
            path: path.to_path_buf(),
            source,
        }),
    }
}
