//! The environment variables Cranky depends on, each wrapped in its own type.
use std::path::PathBuf;

mod app_environment;
mod assets_dir;
mod config_dir;
mod instance;
mod log_queue;
mod pulse;

pub use app_environment::{AppEnvironment, BaseDirectories, XdgDirs};
pub use assets_dir::{AssetsDir, AssetsDirError};
pub use config_dir::{ConfigDirOrigin, ConfigFile, CrankyConfigDir};
pub use instance::{InstanceName, InstanceNameError};
pub use log_queue::LogQueue;
pub use pulse::PulseEnvironment;

/// The user's `$HOME`, root of the `~/.config` fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeDir(PathBuf);
impl HomeDir {
    /// Wraps the path as read; it is not checked to exist.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self(path)
    }

    #[must_use]
    pub(crate) const fn as_path(&self) -> &PathBuf {
        &self.0
    }
}

/// `$XDG_STATE_HOME`, or `~/.local/state` when it is unset, empty or not an absolute path, as the
/// XDG Base Directory specification requires; the logs of each instance are kept under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdgStateHome(PathBuf);
impl XdgStateHome {
    /// Wraps the path as resolved; it is not checked to exist.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// Resolves the directory from the value of `$XDG_STATE_HOME` (`None` when unset) and the
    /// home directory.
    #[must_use]
    pub fn resolve(xdg_state_home: Option<&str>, home: &HomeDir) -> Self {
        let xdg = xdg_state_home
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        Self(xdg.unwrap_or_else(|| home.as_path().join(".local").join("state")))
    }

    /// The directory the state of every instance lives under.
    #[must_use]
    pub const fn as_path(&self) -> &PathBuf {
        &self.0
    }
}

/// `$XDG_RUNTIME_DIR`, where the shared-memory buffer files are created and the Hyprland IPC
/// sockets live; required.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdgRuntimeDir(PathBuf);
impl XdgRuntimeDir {
    /// Wraps the path as read; it is not checked to exist.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// The directory the shared-memory buffers and the IPC sockets are created in.
    #[must_use]
    pub const fn as_path(&self) -> &PathBuf {
        &self.0
    }
}

/// Tracing filter directive from `$RUST_LOG`, `cranky=info` when unset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustLog(String);
impl RustLog {
    /// Wraps the directive as read; tracing setup parses it.
    #[must_use]
    pub const fn new(log: String) -> Self {
        Self(log)
    }

    /// The filter directive as read, for tracing setup to parse.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// `$HYPRLAND_INSTANCE_SIGNATURE`, naming the directory of the running Hyprland's IPC sockets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyprlandInstanceSignature(String);
impl HyprlandInstanceSignature {
    /// Wraps the signature as read; it is not checked against a running Hyprland.
    #[must_use]
    pub const fn new(sig: String) -> Self {
        Self(sig)
    }

    /// The signature, which names the directory of Hyprland's IPC sockets.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> HomeDir {
        HomeDir::new(PathBuf::from("/home/someone"))
    }

    #[test]
    fn test_an_absolute_state_home_is_used() {
        let state = XdgStateHome::resolve(Some("/data/state"), &home());
        assert_eq!(state.as_path(), &PathBuf::from("/data/state"));
    }

    #[test]
    fn test_an_unset_empty_or_relative_state_home_falls_back_to_local_state() {
        for value in [None, Some(""), Some("state")] {
            let state = XdgStateHome::resolve(value, &home());
            assert_eq!(
                state.as_path(),
                &PathBuf::from("/home/someone/.local/state"),
                "{value:?}"
            );
        }
    }
}
