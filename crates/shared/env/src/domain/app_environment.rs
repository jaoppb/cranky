//! The environment the app runs in, bundled once at startup.
use super::{
    AssetsDir, ConfigFile, CrankyConfigDir, HyprlandInstanceSignature, InstanceName, LogQueue,
    PulseEnvironment, RustLog, XdgRuntimeDir, XdgStateHome,
};
use std::path::PathBuf;

/// The directories derived from the XDG variables: state, cranky config and runtime.
///
/// Unlike the other two, `config` is the `cranky` subdirectory of the config base, not
/// `$XDG_CONFIG_HOME` itself.
#[derive(Debug, Clone)]
pub struct XdgDirs {
    state: XdgStateHome,
    config: CrankyConfigDir,
    runtime: XdgRuntimeDir,
}

impl XdgDirs {
    /// Bundles the three directories as already resolved.
    #[must_use]
    pub const fn new(state: XdgStateHome, config: CrankyConfigDir, runtime: XdgRuntimeDir) -> Self {
        Self {
            state,
            config,
            runtime,
        }
    }
}

/// The directories the app keeps its files under: the XDG ones.
#[derive(Debug, Clone)]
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
#[derive(Debug, Clone)]
pub struct AppEnvironment {
    directories: BaseDirectories,
    rust_log: RustLog,
    hyprland_instance_signature: Option<HyprlandInstanceSignature>,
    config_file: Option<PathBuf>,
    assets_dir: Option<AssetsDir>,
    instance: Option<InstanceName>,
    pulse: PulseEnvironment,
    log_queue: LogQueue,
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
            pulse: PulseEnvironment::empty(),
            log_queue: LogQueue::standard(),
        }
    }

    /// Makes `path` the configuration file instead of `config.toml` in the config directory.
    #[must_use]
    pub fn with_config_file(mut self, path: PathBuf) -> Self {
        self.config_file = Some(path);
        self
    }

    /// Reads the builtin modules and styles from `dir` before the copy in the binary; the user's
    /// own overrides in the config directory still win.
    #[must_use]
    pub fn with_assets_dir(mut self, dir: AssetsDir) -> Self {
        self.assets_dir = Some(dir);
        self
    }

    /// Names the instance explicitly, instead of `default`.
    #[must_use]
    pub fn with_instance(mut self, instance: InstanceName) -> Self {
        self.instance = Some(instance);
        self
    }

    /// Sets what the audio adapter needs to find a Pulse server.
    #[must_use]
    pub fn with_pulse(mut self, pulse: PulseEnvironment) -> Self {
        self.pulse = pulse;
        self
    }

    /// Sets the size of the queue the log file is written through, instead of the standard one.
    #[must_use]
    pub fn with_log_queue(mut self, log_queue: LogQueue) -> Self {
        self.log_queue = log_queue;
        self
    }

    /// The size of the queue the log file is written through.
    #[must_use]
    pub const fn log_queue(&self) -> &LogQueue {
        &self.log_queue
    }

    /// Where a Pulse server and its cookie are looked for.
    #[must_use]
    pub const fn pulse(&self) -> &PulseEnvironment {
        &self.pulse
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

    /// The directory of builtin modules and styles that replaces the binary's copy, when one was
    /// given.
    #[must_use]
    pub const fn assets_dir(&self) -> Option<&AssetsDir> {
        self.assets_dir.as_ref()
    }

    /// The name of this instance: the explicit one, else `default`, whatever `$WAYLAND_DISPLAY`
    /// holds.
    #[must_use]
    pub fn instance(&self) -> InstanceName {
        self.instance.clone().unwrap_or_else(InstanceName::unnamed)
    }

    /// Where the state of every instance is kept.
    #[must_use]
    pub const fn xdg_state_home(&self) -> &XdgStateHome {
        &self.directories.xdg.state
    }

    /// The folder that holds the state directory of every instance: `cranky` under the state home.
    #[must_use]
    pub fn state_root(&self) -> PathBuf {
        self.xdg_state_home().as_path().join("cranky")
    }

    /// Where this instance keeps what it writes (logs, and later stats and crash reports): its
    /// name under [`state_root`](Self::state_root). Nothing is created.
    #[must_use]
    pub fn state_dir(&self) -> PathBuf {
        self.state_root().join(self.instance().as_str())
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
                XdgStateHome::new(PathBuf::from("/var/state/someone")),
                CrankyConfigDir::new(PathBuf::from("/etc/someone/cranky")),
                XdgRuntimeDir::new(PathBuf::from("/run/user/1000")),
            )),
            RustLog::new("cranky=debug".to_string()),
            Some(HyprlandInstanceSignature::new("abc123".to_string())),
        );
        assert_eq!(
            env.xdg_state_home().as_path(),
            Path::new("/var/state/someone")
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

    #[test]
    fn test_each_instance_has_its_own_state_dir_under_cranky() {
        let default = plain_env();
        let dev = plain_env().with_instance(InstanceName::parse("dev").unwrap());
        assert_eq!(default.state_root(), Path::new("/state/cranky"));
        assert_eq!(default.state_dir(), Path::new("/state/cranky/default"));
        assert_eq!(dev.state_dir(), Path::new("/state/cranky/dev"));
    }

    fn plain_env() -> AppEnvironment {
        AppEnvironment::new(
            BaseDirectories::new(XdgDirs::new(
                XdgStateHome::new(PathBuf::from("/state")),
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
    fn test_instance_is_the_explicit_name_when_given() {
        let env = plain_env().with_instance(InstanceName::parse("dev").unwrap());
        assert_eq!(env.instance().as_str(), "dev");
    }

    #[test]
    fn test_the_log_queue_is_the_standard_one_until_one_is_given() {
        assert_eq!(plain_env().log_queue(), &LogQueue::standard());
        let env = plain_env().with_log_queue(LogQueue::resolve(Some("8")));
        assert_eq!(env.log_queue().lines(), 8);
    }

    #[test]
    fn test_instance_without_a_name_is_default() {
        assert_eq!(plain_env().instance().as_str(), "default");
    }
}
