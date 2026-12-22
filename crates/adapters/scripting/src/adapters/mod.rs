//! The Lua and Rhai engines, each loading a script source into an `AnyModulePort`.
use cranky_config::domain::{EngineId, FileExtension};
#[cfg(test)]
mod audio_parity_tests;
#[cfg(test)]
mod audio_sys_parity_tests;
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
pub mod lua;
#[cfg(test)]
mod mpris_parity_tests;
#[cfg(test)]
mod mpris_sys_parity_tests;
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
mod test_support;

use crate::ports::{ModuleError, ScriptEnginePort};
use cranky_module_runtime::ports::AnyModulePort;

/// The Rhai engine: loads a module's `.rhai` script into a module port.
#[derive(Debug)]
pub struct RhaiEngineAdapter;

impl ScriptEnginePort for RhaiEngineAdapter {
    fn id(&self) -> EngineId {
        EngineId::new("rhai")
    }

    fn file_extension(&self) -> FileExtension {
        FileExtension::new("rhai")
    }

    fn load_module(&self, name: &str, source: &str) -> Result<Box<dyn AnyModulePort>, ModuleError> {
        let module = rhai::RhaiModule::new(name.to_string(), source)?;
        Ok(Box::new(module))
    }
}

/// The Lua engine: loads a module's `.lua` script into a module port.
#[derive(Debug)]
pub struct LuaEngineAdapter;

impl ScriptEnginePort for LuaEngineAdapter {
    fn id(&self) -> EngineId {
        EngineId::new("lua")
    }

    fn file_extension(&self) -> FileExtension {
        FileExtension::new("lua")
    }

    fn load_module(&self, name: &str, source: &str) -> Result<Box<dyn AnyModulePort>, ModuleError> {
        let module = lua::LuaModule::new(name.to_string(), source.to_string());
        Ok(Box::new(module))
    }
}
