//! The directory builtin widgets and styles are read from instead of the binary's copy.
use std::path::{Path, PathBuf};

/// Why a path cannot be the assets directory.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AssetsDirError {
    /// The path does not exist or is not a directory; carries it.
    #[error("The assets directory {0:?} does not exist or is not a directory")]
    NotADirectory(PathBuf),
}

/// A directory laid out like the repository's `assets/`, with `widgets/` and `styles/` in it.
///
/// Both subdirectories are optional: a file missing from either is read from the binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetsDir(PathBuf);

impl AssetsDir {
    /// Wraps the path as given, unchecked, for tests that name a directory they never read.
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// Wraps `path`, which a person named with `--assets-dir` or `CRANKY_ASSETS_DIR`.
    ///
    /// # Errors
    ///
    /// Returns [`AssetsDirError::NotADirectory`] when `path` is not an existing directory.
    pub fn open(path: PathBuf) -> Result<Self, AssetsDirError> {
        if path.is_dir() {
            Ok(Self(path))
        } else {
            Err(AssetsDirError::NotADirectory(path))
        }
    }

    /// The directory itself.
    #[must_use]
    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// Where the module scripts are, `widgets/` under the assets directory.
    #[must_use]
    pub fn widgets_dir(&self) -> PathBuf {
        self.0.join("widgets")
    }

    /// Where the style sheets are, `styles/` under the assets directory.
    #[must_use]
    pub fn styles_dir(&self) -> PathBuf {
        self.0.join("styles")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_subdirectories_follow_the_repository_layout() {
        let dir = AssetsDir::new(PathBuf::from("/repo/assets"));
        assert_eq!(dir.as_path(), Path::new("/repo/assets"));
        assert_eq!(dir.widgets_dir(), Path::new("/repo/assets/widgets"));
        assert_eq!(dir.styles_dir(), Path::new("/repo/assets/styles"));
    }

    #[test]
    fn test_open_accepts_a_directory_and_rejects_a_file_or_nothing() {
        let home = crate::test_utils::TestHome::new("assets-dir");
        let file = home.path().join("file");
        std::fs::write(&file, "").unwrap();

        assert!(AssetsDir::open(home.path().to_path_buf()).is_ok());
        for path in [file, home.path().join("missing")] {
            assert_eq!(
                AssetsDir::open(path.clone()),
                Err(AssetsDirError::NotADirectory(path))
            );
        }
    }
}
