//! The environment variables Cranky depends on, each wrapped in its own type.
use std::path::PathBuf;

mod app_environment;
mod assets_dir;
mod config_dir;
mod instance;

pub use app_environment::{AppEnvironment, BaseDirectories, XdgDirs};
pub use assets_dir::{AssetsDir, AssetsDirError};
pub use config_dir::{ConfigDirOrigin, ConfigFile, CrankyConfigDir};
pub use instance::{InstanceName, InstanceNameError};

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

/// `$XDG_CACHE_HOME`, or `~/.cache` when unset; the log files are written under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdgCacheHome(PathBuf);
impl XdgCacheHome {
    /// Wraps the path as resolved; it is not checked to exist.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// The directory the cache and the log files live under.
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
