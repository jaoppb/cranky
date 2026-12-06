//! The Lua and Rhai engines, each loading a script source into an `AnyModulePort`.
use crate::shared::config::domain::{EngineId, FileExtension};
pub mod lua;
pub mod rhai;
mod subscriptions;
#[cfg(test)]
mod test_support;
mod time_table;

use crate::features::module_runtime::ports::AnyModulePort;
use crate::shared::scripting::ports::{ModuleError, ScriptEnginePort};

pub(crate) struct RhaiEngineAdapter;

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

pub(crate) struct LuaEngineAdapter;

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
