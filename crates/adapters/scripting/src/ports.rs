//! The script engine port the builtins loader loads module sources through, and its error.
use cranky_config::domain::{EngineId, FileExtension};
use cranky_module_runtime::ports::AnyModulePort;
use thiserror::Error;

/// Failure to compile or set up a module script.
#[derive(Error, Debug, PartialEq, Eq)]
pub enum ModuleError {
    /// The engine rejected the script; `message` names the module and the engine's error.
    #[error("Internal module error: {message}")]
    Internal {
        /// The module name and the engine's error, as text.
        message: String,
    },
}

/// Where the engines read the libraries a script imports from.
pub trait LibrarySourcePort: Send + Sync {
    /// The source of the library `name` with the engine's file `extension`, if there is one.
    #[must_use]
    fn library(&self, name: &str, extension: &str) -> Option<String>;
}

/// A scripting language the bar can run a module in.
pub trait ScriptEnginePort: Send + Sync {
    /// The name the configuration pins the engine by.
    #[must_use]
    fn id(&self) -> EngineId;
    /// The extension of this engine's script files.
    #[must_use]
    fn file_extension(&self) -> FileExtension;
    /// # Errors
    ///
    /// Returns `ModuleError` if module loading fails.
    fn load_module(&self, name: &str, source: &str) -> Result<Box<dyn AnyModulePort>, ModuleError>;
}
