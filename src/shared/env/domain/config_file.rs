//! The configuration file the bar loads, and how it was chosen.
use std::path::{Path, PathBuf};

/// The `config.toml` the bar loads: either the one in the config directory, which the bundled
/// default replaces when it is missing, or one the person named, which must exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigFile {
    /// `config.toml` in the config directory; a missing file falls back to the bundled default.
    Default(PathBuf),
    /// A path from `--config` or `CRANKY_CONFIG`; a missing file is an error.
    Explicit(PathBuf),
}

impl ConfigFile {
    /// The path of the file, whichever way it was chosen.
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::Default(path) | Self::Explicit(path) => path,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_path_is_the_same_for_both_choices() {
        let path = PathBuf::from("/etc/cranky/config.toml");
        assert_eq!(ConfigFile::Default(path.clone()).path(), path);
        assert_eq!(ConfigFile::Explicit(path.clone()).path(), path);
    }
}
