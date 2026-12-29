//! The Lua and Rhai engines, each loading a script source into an `AnyModulePort`.
use cranky_config::domain::{EngineId, FileExtension};
#[cfg(test)]
mod audio_parity_tests;
#[cfg(test)]
mod audio_sys_parity_tests;
#[cfg(test)]
mod bar_global_parity_tests;
#[cfg(test)]
mod bound_call_parity_tests;
#[cfg(test)]
mod brightness_parity_tests;
#[cfg(test)]
mod config_bars_parity_tests;
#[cfg(test)]
mod ctx_parity_tests;
#[cfg(test)]
mod format_parity_tests;
#[cfg(test)]
mod hyprland_parity_tests;
#[cfg(test)]
mod library_parity_tests;
pub mod lua;
#[cfg(test)]
mod monitor_size_parity_tests;
#[cfg(test)]
mod mpris_parity_tests;
#[cfg(test)]
mod mpris_sys_parity_tests;
#[cfg(test)]
mod notifications_action_parity_tests;
#[cfg(test)]
mod notifications_parity_tests;
#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod popup_parity_tests;
#[cfg(test)]
mod process_watch_parity_tests;
pub mod rhai;
#[cfg(test)]
mod script_error_parity_tests;
mod shared;
#[cfg(test)]
mod slider_parity_tests;
#[cfg(test)]
mod surface_name_parity_tests;
#[cfg(test)]
mod systray_menu_parity_tests;
#[cfg(test)]
mod test_support;

use crate::ports::{LibrarySourcePort, ModuleError, ScriptEnginePort};
use cranky_module_runtime::ports::AnyModulePort;
use shared::library::{Libraries, NoLibraries};
use std::sync::Arc;

/// The Rhai engine: loads a module's `.rhai` script into a module port.
pub struct RhaiEngineAdapter {
    libraries: Arc<dyn LibrarySourcePort>,
}

impl RhaiEngineAdapter {
    /// An engine whose modules import the libraries of `libraries`.
    #[must_use]
    pub fn new(libraries: Arc<dyn LibrarySourcePort>) -> Self {
        Self { libraries }
    }
}

/// An engine whose modules find no library.
impl Default for RhaiEngineAdapter {
    fn default() -> Self {
        Self::new(Arc::new(NoLibraries))
    }
}

impl std::fmt::Debug for RhaiEngineAdapter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RhaiEngineAdapter")
            .finish_non_exhaustive()
    }
}

impl ScriptEnginePort for RhaiEngineAdapter {
    fn id(&self) -> EngineId {
        EngineId::new("rhai")
    }

    fn file_extension(&self) -> FileExtension {
        FileExtension::new("rhai")
    }

    fn load_module(&self, name: &str, source: &str) -> Result<Box<dyn AnyModulePort>, ModuleError> {
        let libraries = Libraries::new(Arc::clone(&self.libraries), "rhai");
        let module = rhai::RhaiModule::with_libraries(name.to_string(), source, libraries)?;
        Ok(Box::new(module))
    }
}

/// The Lua engine: loads a module's `.lua` script into a module port.
pub struct LuaEngineAdapter {
    libraries: Arc<dyn LibrarySourcePort>,
}

impl LuaEngineAdapter {
    /// An engine whose modules import the libraries of `libraries`.
    #[must_use]
    pub fn new(libraries: Arc<dyn LibrarySourcePort>) -> Self {
        Self { libraries }
    }
}

/// An engine whose modules find no library.
impl Default for LuaEngineAdapter {
    fn default() -> Self {
        Self::new(Arc::new(NoLibraries))
    }
}

impl std::fmt::Debug for LuaEngineAdapter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LuaEngineAdapter")
            .finish_non_exhaustive()
    }
}

impl ScriptEnginePort for LuaEngineAdapter {
    fn id(&self) -> EngineId {
        EngineId::new("lua")
    }

    fn file_extension(&self) -> FileExtension {
        FileExtension::new("lua")
    }

    fn load_module(&self, name: &str, source: &str) -> Result<Box<dyn AnyModulePort>, ModuleError> {
        let libraries = Libraries::new(Arc::clone(&self.libraries), "lua");
        let module =
            lua::LuaModule::with_libraries(name.to_string(), source.to_string(), libraries);
        Ok(Box::new(module))
    }
}
