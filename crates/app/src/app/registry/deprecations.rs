//! Warns once about each module that uses a deprecated name.
use crate::app::deprecations::deprecation_of;
use cranky_config::domain::ModuleConfig;
use cranky_module_runtime::ports::AnyModulePort;
use cranky_primitives::ModuleName;
use std::collections::HashSet;
use std::sync::Mutex;

/// The modules already warned about, so each is warned about once for the whole run, however
/// many bars hold it and however often it is loaded again.
#[derive(Debug, Default)]
pub(super) struct DeprecationWarnings {
    warned: Mutex<HashSet<ModuleName>>,
}

impl DeprecationWarnings {
    /// Logs what `module`, loaded as `config` says, uses that is deprecated, unless a module of
    /// that name was warned about before.
    pub(super) fn check(&self, module: &dyn AnyModulePort, config: &ModuleConfig) {
        let Some(said) = deprecation_of(module, config) else {
            return;
        };
        let first_seen = self
            .warned
            .lock()
            .is_ok_and(|mut warned| warned.insert(config.name().clone()));
        if first_seen {
            log_deprecation(&said);
        }
    }
}

/// Logs `said`, the deprecated names a module uses.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_deprecation(said: &str) {
    tracing::warn!("{said}");
}
