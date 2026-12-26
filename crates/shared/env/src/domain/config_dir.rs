//! The resolved directory of the user's configuration, and the configuration file the bar loads
//! from it or from the path the person named.
use super::HomeDir;
use std::path::{Path, PathBuf};

/// The directory of the user's `config.toml`, `modules/`, `lib/` and `styles/`.
///
/// It is `cranky` under `$XDG_CONFIG_HOME`, or under `~/.config` when that variable is unset,
/// empty, not valid Unicode or not an absolute path, as the XDG Base Directory specification
/// requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrankyConfigDir {
    path: PathBuf,
    origin: ConfigDirOrigin,
}

/// The rule that picked the config directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigDirOrigin {
    /// An absolute `$XDG_CONFIG_HOME`.
    Xdg,
    /// `~/.config`, because `$XDG_CONFIG_HOME` gave nothing usable.
    Default,
}

impl CrankyConfigDir {
    /// Wraps the path as resolved, counted as the default; it is not checked to exist.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self {
            path,
            origin: ConfigDirOrigin::Default,
        }
    }

    /// Resolves the directory from the value of `$XDG_CONFIG_HOME` (`None` when unset) and the
    /// home directory.
    #[must_use]
    pub fn resolve(xdg_config_home: Option<&str>, home: &HomeDir) -> Self {
        let xdg = absolute_config_home(xdg_config_home);
        let origin = if xdg.is_some() {
            ConfigDirOrigin::Xdg
        } else {
            ConfigDirOrigin::Default
        };
        let base = xdg.unwrap_or_else(|| home.as_path().join(".config"));
        Self {
            path: base.join("cranky"),
            origin,
        }
    }

    /// The rule that picked the directory.
    #[must_use]
    pub const fn origin(&self) -> ConfigDirOrigin {
        self.origin
    }

    /// Where the user's module scripts are, `modules/` in the config directory.
    #[must_use]
    pub fn modules_dir(&self) -> PathBuf {
        self.path.join("modules")
    }

    /// Where the user's script libraries are, `lib/` in the config directory.
    #[must_use]
    pub fn lib_dir(&self) -> PathBuf {
        self.path.join("lib")
    }

    /// Where the user's images are, `images/` in the config directory.
    #[must_use]
    pub fn images_dir(&self) -> PathBuf {
        self.path.join("images")
    }

    /// Where the user's style sheets are, `styles/` in the config directory.
    #[must_use]
    pub fn styles_dir(&self) -> PathBuf {
        self.path.join("styles")
    }

    /// The directory itself, not checked to exist.
    #[must_use]
    pub const fn as_path(&self) -> &PathBuf {
        &self.path
    }
}

/// `$XDG_CONFIG_HOME` when it is an absolute path, as the XDG Base Directory specification requires.
fn absolute_config_home(xdg_config_home: Option<&str>) -> Option<PathBuf> {
    xdg_config_home
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// The XDG config base: `$XDG_CONFIG_HOME` when usable, else `~/.config`.
pub(super) fn config_base(xdg_config_home: Option<&str>, home: &HomeDir) -> PathBuf {
    absolute_config_home(xdg_config_home).unwrap_or_else(|| home.as_path().join(".config"))
}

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

    fn resolved(value: Option<&str>) -> PathBuf {
        let home = HomeDir::new(PathBuf::from("/home/someone"));
        CrankyConfigDir::resolve(value, &home).as_path().clone()
    }

    #[test]
    fn test_config_dir_uses_an_absolute_xdg_config_home() {
        assert_eq!(resolved(Some("/etc/xdg")), Path::new("/etc/xdg/cranky"));
    }

    #[test]
    fn test_the_subdirectories_are_in_the_config_directory() {
        let dir = CrankyConfigDir::new(PathBuf::from("/x"));
        assert_eq!(dir.modules_dir(), Path::new("/x/modules"));
        assert_eq!(dir.lib_dir(), Path::new("/x/lib"));
        assert_eq!(dir.styles_dir(), Path::new("/x/styles"));
    }

    #[test]
    fn test_config_dir_records_which_rule_picked_it() {
        let home = HomeDir::new(PathBuf::from("/home/someone"));
        let origin = |value| CrankyConfigDir::resolve(value, &home).origin();
        assert_eq!(origin(Some("/etc/xdg")), ConfigDirOrigin::Xdg);
        for value in [None, Some(""), Some("relative")] {
            assert_eq!(origin(value), ConfigDirOrigin::Default, "{value:?}");
        }
        let given = CrankyConfigDir::new(PathBuf::from("/x"));
        assert_eq!(given.origin(), ConfigDirOrigin::Default);
    }

    #[test]
    fn test_config_dir_falls_back_to_home_when_unset() {
        assert_eq!(resolved(None), Path::new("/home/someone/.config/cranky"));
    }

    #[test]
    fn test_config_dir_falls_back_to_home_when_empty() {
        assert_eq!(
            resolved(Some("")),
            Path::new("/home/someone/.config/cranky")
        );
    }

    #[test]
    fn test_config_dir_falls_back_to_home_when_relative() {
        assert_eq!(
            resolved(Some("relative/xdg")),
            Path::new("/home/someone/.config/cranky")
        );
    }

    #[test]
    fn test_config_dir_keeps_an_absolute_xdg_config_home_with_a_trailing_slash() {
        assert_eq!(resolved(Some("/etc/xdg/")), Path::new("/etc/xdg/cranky"));
    }

    #[test]
    fn test_config_dir_treats_a_tilde_as_relative() {
        assert_eq!(
            resolved(Some("~")),
            Path::new("/home/someone/.config/cranky")
        );
    }

    #[test]
    fn test_path_is_the_same_for_both_choices() {
        let path = PathBuf::from("/etc/cranky/config.toml");
        assert_eq!(ConfigFile::Default(path.clone()).path(), path);
        assert_eq!(ConfigFile::Explicit(path.clone()).path(), path);
    }
}
