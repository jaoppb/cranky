//! The directory builtin modules and styles are read from instead of the binary's copy.
use std::path::{Path, PathBuf};

/// Why a path cannot be the assets directory.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AssetsDirError {
    /// The path does not exist or is not a directory; carries it.
    #[error("The assets directory {0:?} does not exist or is not a directory")]
    NotADirectory(PathBuf),
    /// The directory still has the `widgets/` folder that `modules/` replaced; carries it.
    #[error(
        "The assets directory {0:?} has a widgets/ folder and no modules/: widgets/ is now called \
         modules/, so rename the folder"
    )]
    LeftoverWidgets(PathBuf),
}

/// A directory laid out like the repository's `assets/`, with `modules/`, `lib/` and `styles/`
/// in it.
///
/// Every subdirectory is optional: a file missing from either is read from the binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetsDir(PathBuf);

impl AssetsDir {
    /// Wraps the path as given, unchecked, for callers that name a directory they never read.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// Wraps `path`, which a person named with `--assets-dir` or `CRANKY_ASSETS_DIR`.
    ///
    /// # Errors
    ///
    /// Returns [`AssetsDirError::NotADirectory`] when `path` is not an existing directory, and
    /// [`AssetsDirError::LeftoverWidgets`] when it has `widgets/` and no `modules/`.
    pub fn open(path: PathBuf) -> Result<Self, AssetsDirError> {
        if !path.is_dir() {
            return Err(AssetsDirError::NotADirectory(path));
        }
        let dir = Self(path);
        if dir.0.join("widgets").is_dir() && !dir.modules_dir().is_dir() {
            return Err(AssetsDirError::LeftoverWidgets(dir.0));
        }
        Ok(dir)
    }

    /// The directory itself.
    #[must_use]
    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// Where the module scripts are, `modules/` under the assets directory.
    #[must_use]
    pub fn modules_dir(&self) -> PathBuf {
        self.0.join("modules")
    }

    /// Where the script libraries are, `lib/` under the assets directory.
    #[must_use]
    pub fn lib_dir(&self) -> PathBuf {
        self.0.join("lib")
    }

    /// Where the images are, `images/` under the assets directory.
    #[must_use]
    pub fn images_dir(&self) -> PathBuf {
        self.0.join("images")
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
        assert_eq!(dir.modules_dir(), Path::new("/repo/assets/modules"));
        assert_eq!(dir.styles_dir(), Path::new("/repo/assets/styles"));
        assert_eq!(dir.lib_dir(), Path::new("/repo/assets/lib"));
    }

    #[test]
    fn test_open_accepts_a_directory_and_rejects_a_file_or_nothing() {
        let home = std::env::temp_dir().join(format!("cranky-assets-dir-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let file = home.join("file");
        std::fs::write(&file, "").unwrap();

        assert!(AssetsDir::open(home.clone()).is_ok());
        for path in [file, home.join("missing")] {
            assert_eq!(
                AssetsDir::open(path.clone()),
                Err(AssetsDirError::NotADirectory(path))
            );
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn test_open_rejects_a_leftover_widgets_folder_only_without_modules() {
        let home =
            std::env::temp_dir().join(format!("cranky-assets-leftover-{}", std::process::id()));
        std::fs::create_dir_all(home.join("widgets")).unwrap();

        assert_eq!(
            AssetsDir::open(home.clone()),
            Err(AssetsDirError::LeftoverWidgets(home.clone()))
        );
        std::fs::create_dir_all(home.join("modules")).unwrap();
        assert!(AssetsDir::open(home.clone()).is_ok());
        std::fs::remove_dir_all(&home).unwrap();
    }
}
