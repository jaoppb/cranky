//! The environment the app runs in, bundled once at startup.
use super::{
    AssetsDir, ConfigFile, CrankyConfigDir, HyprlandInstanceSignature, InstanceName,
    InstanceNameError, RustLog, XdgCacheHome, XdgRuntimeDir,
};
use std::path::PathBuf;

/// The directories derived from the XDG variables: cache, cranky config and runtime.
///
/// Unlike the other two, `config` is the `cranky` subdirectory of the config base, not
/// `$XDG_CONFIG_HOME` itself.
#[derive(Debug)]
pub struct XdgDirs {
    cache: XdgCacheHome,
    config: CrankyConfigDir,
    runtime: XdgRuntimeDir,
}

impl XdgDirs {
    /// Bundles the three directories as already resolved.
    #[must_use]
    pub const fn new(cache: XdgCacheHome, config: CrankyConfigDir, runtime: XdgRuntimeDir) -> Self {
        Self {
            cache,
            config,
            runtime,
        }
    }
}

/// The directories the app keeps its files under: the XDG ones.
#[derive(Debug)]
pub struct BaseDirectories {
    xdg: XdgDirs,
}

impl BaseDirectories {
    /// Bundles the XDG directories as already read.
    #[must_use]
    pub const fn new(xdg: XdgDirs) -> Self {
        Self { xdg }
    }
}

/// Everything the app reads from the process environment, captured once at startup.
#[derive(Debug)]
pub struct AppEnvironment {
    directories: BaseDirectories,
    rust_log: RustLog,
    hyprland_instance_signature: Option<HyprlandInstanceSignature>,
    config_file: Option<PathBuf>,
    assets_dir: Option<AssetsDir>,
    instance: Option<InstanceName>,
    wayland_display: Option<String>,
}

impl AppEnvironment {
    /// Bundles already-read values; the Hyprland signature is `None` outside a Hyprland session.
    #[must_use]
    pub const fn new(
        directories: BaseDirectories,
        rust_log: RustLog,
        hyprland_instance_signature: Option<HyprlandInstanceSignature>,
    ) -> Self {
        Self {
            directories,
            rust_log,
            hyprland_instance_signature,
            config_file: None,
            assets_dir: None,
            instance: None,
            wayland_display: None,
        }
    }

    /// Makes `path` the configuration file instead of `config.toml` in the config directory.
    #[must_use]
    pub fn with_config_file(mut self, path: PathBuf) -> Self {
        self.config_file = Some(path);
        self
    }

    /// Reads the builtin widgets and styles from `dir` before the copy in the binary; the user's
    /// own overrides in the config directory still win.
    #[must_use]
    pub fn with_assets_dir(mut self, dir: AssetsDir) -> Self {
        self.assets_dir = Some(dir);
        self
    }

    /// Names the instance explicitly, which wins over `$WAYLAND_DISPLAY`.
    #[must_use]
    pub fn with_instance(mut self, instance: InstanceName) -> Self {
        self.instance = Some(instance);
        self
    }

    /// Records `$WAYLAND_DISPLAY` (`None` when unset), the instance name when none is given; it
    /// is not checked until [`Self::instance`] is asked for.
    #[must_use]
    pub fn with_wayland_display(mut self, display: Option<String>) -> Self {
        self.wayland_display = display;
        self
    }

    /// The configuration file to load: the explicit one when given, else `config.toml` in the
    /// config directory.
    #[must_use]
    pub fn config_file(&self) -> ConfigFile {
        self.config_file.clone().map_or_else(
            || ConfigFile::Default(self.config_dir().as_path().join("config.toml")),
            ConfigFile::Explicit,
        )
    }

    /// The directory of builtin widgets and styles that replaces the binary's copy, when one was
    /// given.
    #[must_use]
    pub const fn assets_dir(&self) -> Option<&AssetsDir> {
        self.assets_dir.as_ref()
    }

    /// The name of this instance: the explicit one, else `$WAYLAND_DISPLAY`.
    ///
    /// # Errors
    ///
    /// Returns an [`InstanceNameError`] when no name was given and `$WAYLAND_DISPLAY` is unset
    /// or not a valid name, which only a command that needs the instance reports.
    pub fn instance(&self) -> Result<InstanceName, InstanceNameError> {
        if let Some(instance) = &self.instance {
            return Ok(instance.clone());
        }
        let display = self.wayland_display.as_deref();
        InstanceName::parse(display.ok_or(InstanceNameError::Unset)?)
    }

    /// Where the cache and the log files are kept.
    #[must_use]
    pub const fn xdg_cache_home(&self) -> &XdgCacheHome {
        &self.directories.xdg.cache
    }

    /// The resolved directory of the user's configuration, modules and styles.
    #[must_use]
    pub const fn config_dir(&self) -> &CrankyConfigDir {
        &self.directories.xdg.config
    }

    /// Where the shared-memory buffer files and the IPC sockets are created.
    #[must_use]
    pub const fn xdg_runtime_dir(&self) -> &XdgRuntimeDir {
        &self.directories.xdg.runtime
    }

    /// The tracing filter directive, `cranky=info` when `$RUST_LOG` is unset.
    #[must_use]
    pub const fn rust_log(&self) -> &RustLog {
        &self.rust_log
    }

    /// The running Hyprland's instance signature, `None` outside a Hyprland session.
    #[must_use]
    pub const fn hyprland_instance_signature(&self) -> Option<&HyprlandInstanceSignature> {
        self.hyprland_instance_signature.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    #[test]
    fn test_app_environment_keeps_each_value_in_its_place() {
        let env = AppEnvironment::new(
            BaseDirectories::new(XdgDirs::new(
                XdgCacheHome::new(PathBuf::from("/var/cache/someone")),
                CrankyConfigDir::new(PathBuf::from("/etc/someone/cranky")),
                XdgRuntimeDir::new(PathBuf::from("/run/user/1000")),
            )),
            RustLog::new("cranky=debug".to_string()),
            Some(HyprlandInstanceSignature::new("abc123".to_string())),
        );
        assert_eq!(
            env.xdg_cache_home().as_path(),
            Path::new("/var/cache/someone")
        );
        assert_eq!(env.config_dir().as_path(), Path::new("/etc/someone/cranky"));
        assert_eq!(env.xdg_runtime_dir().as_path(), Path::new("/run/user/1000"));
        assert_eq!(env.rust_log().as_str(), "cranky=debug");
        assert_eq!(
            env.hyprland_instance_signature()
                .map(HyprlandInstanceSignature::as_str),
            Some("abc123")
        );
    }

    fn plain_env() -> AppEnvironment {
        AppEnvironment::new(
            BaseDirectories::new(XdgDirs::new(
                XdgCacheHome::new(PathBuf::from("/cache")),
                CrankyConfigDir::new(PathBuf::from("/cfg/cranky")),
                XdgRuntimeDir::new(PathBuf::from("/run")),
            )),
            RustLog::new(String::new()),
            None,
        )
    }

    #[test]
    fn test_config_file_defaults_to_the_config_dir() {
        assert_eq!(
            plain_env().config_file(),
            ConfigFile::Default(PathBuf::from("/cfg/cranky/config.toml"))
        );
    }

    #[test]
    fn test_an_explicit_config_file_replaces_only_the_file() {
        let env = plain_env().with_config_file(PathBuf::from("/tmp/dev.toml"));
        assert_eq!(
            env.config_file(),
            ConfigFile::Explicit(PathBuf::from("/tmp/dev.toml"))
        );
        assert_eq!(env.config_dir().as_path(), Path::new("/cfg/cranky"));
    }

    #[test]
    fn test_no_assets_dir_is_the_default_and_a_given_one_is_kept() {
        assert_eq!(plain_env().assets_dir(), None);
        let dir = AssetsDir::new(PathBuf::from("/repo/assets"));
        let env = plain_env().with_assets_dir(dir.clone());
        assert_eq!(env.assets_dir(), Some(&dir));
        assert_eq!(env.config_dir().as_path(), Path::new("/cfg/cranky"));
    }

    #[test]
    fn test_instance_prefers_the_explicit_name_over_the_display() {
        let env = plain_env()
            .with_wayland_display(Some("wayland-1".to_string()))
            .with_instance(InstanceName::parse("dev").unwrap());
        assert_eq!(env.instance().unwrap().as_str(), "dev");
    }

    #[test]
    fn test_instance_falls_back_to_the_display() {
        let env = plain_env().with_wayland_display(Some("wayland-1".to_string()));
        assert_eq!(env.instance().unwrap().as_str(), "wayland-1");
    }

    #[test]
    fn test_instance_is_checked_only_when_asked_for() {
        assert_eq!(plain_env().instance(), Err(InstanceNameError::Unset));
        let env = plain_env().with_wayland_display(Some("/run/user/1000/wayland-1".to_string()));
        assert_eq!(
            env.instance(),
            Err(InstanceNameError::InvalidCharacter('/'))
        );
    }
}
