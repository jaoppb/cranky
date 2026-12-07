//! Implementations of the environment port.
//!
//! Reads `HOME`, `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, `XDG_RUNTIME_DIR`, `RUST_LOG`,
//! `HYPRLAND_INSTANCE_SIGNATURE` and `WAYLAND_DISPLAY` from the process environment, with
//! fallbacks for the optional ones.
use crate::domain::{
    AppEnvironment, BaseDirectories, CrankyConfigDir, HomeDir, HyprlandInstanceSignature, RustLog,
    XdgCacheHome, XdgDirs, XdgRuntimeDir,
};
use crate::ports::{EnvironmentError, EnvironmentPort};
use std::env;
use std::path::PathBuf;

/// Reads the environment from the running process, through `std::env`.
#[derive(Debug)]
pub struct OsEnvironmentAdapter;

impl OsEnvironmentAdapter {
    /// An adapter over the current process's environment variables.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Default for OsEnvironmentAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl EnvironmentPort for OsEnvironmentAdapter {
    fn read_environment(&self) -> Result<AppEnvironment, EnvironmentError> {
        let home =
            env::var("HOME").map_err(|_| EnvironmentError::MissingVariable("HOME".to_string()))?;
        let home_path = PathBuf::from(&home);

        let xdg_cache_home =
            env::var("XDG_CACHE_HOME").map_or_else(|_| home_path.join(".cache"), PathBuf::from);

        let home_dir = HomeDir::new(home_path);
        let config_dir =
            CrankyConfigDir::resolve(env::var("XDG_CONFIG_HOME").ok().as_deref(), &home_dir);

        let xdg_runtime_dir = env::var("XDG_RUNTIME_DIR")
            .map_err(|_| EnvironmentError::MissingVariable("XDG_RUNTIME_DIR".to_string()))?;

        let rust_log = env::var("RUST_LOG").unwrap_or_else(|_| "cranky=info".to_string());

        let hyprland_instance_signature = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok();

        let app_env = AppEnvironment::new(
            BaseDirectories::new(XdgDirs::new(
                XdgCacheHome::new(xdg_cache_home),
                config_dir,
                XdgRuntimeDir::new(PathBuf::from(xdg_runtime_dir)),
            )),
            RustLog::new(rust_log),
            hyprland_instance_signature.map(HyprlandInstanceSignature::new),
        );
        Ok(app_env.with_wayland_display(env::var("WAYLAND_DISPLAY").ok()))
    }
}
