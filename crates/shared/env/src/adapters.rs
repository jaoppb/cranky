//! Implementations of the environment port.
//!
//! Reads `HOME`, `XDG_STATE_HOME`, `XDG_CONFIG_HOME`, `XDG_RUNTIME_DIR`, `RUST_LOG`,
//! `CRANKY_LOG_QUEUE`, `HYPRLAND_INSTANCE_SIGNATURE`, `PULSE_SERVER` and `PULSE_COOKIE` from the
//! process environment, with fallbacks for the optional ones.
use crate::domain::{
    AppEnvironment, BaseDirectories, CrankyConfigDir, HomeDir, HyprlandInstanceSignature, LogQueue,
    PulseEnvironment, RustLog, XdgDirs, XdgRuntimeDir, XdgStateHome,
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

/// What the audio adapter needs to find a Pulse server, from `PULSE_SERVER`, `PULSE_COOKIE` and
/// the config base.
fn read_pulse(xdg_config_home: Option<&str>, home: &HomeDir) -> PulseEnvironment {
    PulseEnvironment::resolve(xdg_config_home, home)
        .with_server(env::var_os("PULSE_SERVER").map(|value| value.to_string_lossy().into()))
        .with_cookie(env::var_os("PULSE_COOKIE").map(PathBuf::from))
}

/// The size of the log file's queue, from `CRANKY_LOG_QUEUE`.
fn read_log_queue() -> LogQueue {
    let value = env::var_os("CRANKY_LOG_QUEUE").map(|value| value.to_string_lossy().into_owned());
    LogQueue::resolve(value.as_deref())
}

impl EnvironmentPort for OsEnvironmentAdapter {
    fn read_environment(&self) -> Result<AppEnvironment, EnvironmentError> {
        let home =
            env::var("HOME").map_err(|_| EnvironmentError::MissingVariable("HOME".to_string()))?;
        let home_path = PathBuf::from(&home);

        let home_dir = HomeDir::new(home_path);
        let xdg_state_home =
            XdgStateHome::resolve(env::var("XDG_STATE_HOME").ok().as_deref(), &home_dir);
        let xdg_config_home = env::var("XDG_CONFIG_HOME").ok();
        let config_dir = CrankyConfigDir::resolve(xdg_config_home.as_deref(), &home_dir);
        let pulse = read_pulse(xdg_config_home.as_deref(), &home_dir);

        let xdg_runtime_dir = env::var("XDG_RUNTIME_DIR")
            .map_err(|_| EnvironmentError::MissingVariable("XDG_RUNTIME_DIR".to_string()))?;

        let rust_log = env::var("RUST_LOG").unwrap_or_else(|_| "cranky=info".to_string());

        let hyprland_instance_signature = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok();

        Ok(AppEnvironment::new(
            BaseDirectories::new(XdgDirs::new(
                xdg_state_home,
                config_dir,
                XdgRuntimeDir::new(PathBuf::from(xdg_runtime_dir)),
            )),
            RustLog::new(rust_log),
            hyprland_instance_signature.map(HyprlandInstanceSignature::new),
        )
        .with_pulse(pulse)
        .with_log_queue(read_log_queue()))
    }
}
