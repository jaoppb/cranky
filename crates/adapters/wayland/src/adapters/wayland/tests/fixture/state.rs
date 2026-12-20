//! The fixture's `WaylandState` builder.

use super::Fake;
use crate::adapters::wayland::state::WaylandState;
use cranky_config::domain::{Config, PopupConfig, PopupEmbed};
use cranky_env::domain::{
    AppEnvironment, BaseDirectories, CrankyConfigDir, RustLog, XdgDirs, XdgRuntimeDir, XdgStateHome,
};
use cranky_events::signals::SignalHub;
use std::path::PathBuf;
use std::sync::Arc;

impl Fake {
    /// A `WaylandState` with every global bound and `popup.embed = embed`.
    pub(crate) fn state(&self, embed: PopupEmbed) -> WaylandState {
        let popup = PopupConfig::default();
        let config =
            Config::default().with_popup(PopupConfig::new(popup.behavior(), popup.offset(), embed));
        self.state_with(config)
    }

    /// A `WaylandState` with every global bound, reading `config`.
    pub(crate) fn state_with(&self, config: Config) -> WaylandState {
        let app_env = environment_with_runtime_dir(PathBuf::from("/tmp"));
        let (command_tx, _command_rx) = tokio::sync::mpsc::channel(1);
        let mut state = WaylandState::new(Arc::new(SignalHub::new(config)), command_tx, app_env);
        state.compositor = Some(self.compositor.clone());
        state.subcompositor = Some(self.subcompositor.clone());
        state.layer_shell = Some(self.layer_shell.clone());
        state.xdg_wm_base = Some(self.xdg_wm_base.clone());
        state.shm = Some(self.shm.clone());
        state.outputs.viewporter = Some(self.viewporter.clone());
        state.outputs.alpha_modifier = Some(self.alpha_modifier.clone());
        state
    }
}

/// Points `state`'s runtime directory at one that does not exist, so creating
/// any shared-memory buffer fails.
pub fn lose_runtime_dir(state: &mut WaylandState) {
    state.app_env = environment_with_runtime_dir(PathBuf::from("/nonexistent/cranky-runtime"));
}

/// An environment whose home and cache are `/tmp` and whose runtime directory is `runtime_dir`.
#[must_use]
pub fn environment_with_runtime_dir(runtime_dir: PathBuf) -> Arc<AppEnvironment> {
    let tmp = || PathBuf::from("/tmp");
    Arc::new(AppEnvironment::new(
        BaseDirectories::new(XdgDirs::new(
            XdgStateHome::new(tmp()),
            CrankyConfigDir::new(tmp()),
            XdgRuntimeDir::new(runtime_dir),
        )),
        RustLog::new(String::new()),
        None,
    ))
}
