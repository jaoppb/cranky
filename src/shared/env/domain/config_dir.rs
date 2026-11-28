//! The resolved directory of the user's configuration.
use super::HomeDir;
use std::path::PathBuf;

/// The directory of the user's `config.toml`, `modules/` and `styles/`.
///
/// It is `cranky` under `$XDG_CONFIG_HOME`, or under `~/.config` when that variable is unset,
/// empty, not valid Unicode or not an absolute path, as the XDG Base Directory specification
/// requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrankyConfigDir(PathBuf);
impl CrankyConfigDir {
    /// Wraps the path as resolved; it is not checked to exist.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// Resolves the directory from the value of `$XDG_CONFIG_HOME` (`None` when unset) and the
    /// home directory.
    #[must_use]
    pub fn resolve(xdg_config_home: Option<&str>, home: &HomeDir) -> Self {
        let base = xdg_config_home
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.as_path().join(".config"));
        Self(base.join("cranky"))
    }

    /// Where the user's module scripts are, `modules/` in the config directory.
    #[must_use]
    pub(crate) fn modules_dir(&self) -> PathBuf {
        self.0.join("modules")
    }

    /// Where the user's style sheets are, `styles/` in the config directory.
    #[must_use]
    pub(crate) fn styles_dir(&self) -> PathBuf {
        self.0.join("styles")
    }

    #[must_use]
    pub(crate) const fn as_path(&self) -> &PathBuf {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn resolved(value: Option<&str>) -> PathBuf {
        let home = HomeDir::new(PathBuf::from("/home/someone"));
        CrankyConfigDir::resolve(value, &home).as_path().clone()
    }

    #[test]
    fn test_config_dir_uses_an_absolute_xdg_config_home() {
        assert_eq!(resolved(Some("/etc/xdg")), Path::new("/etc/xdg/cranky"));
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
}
