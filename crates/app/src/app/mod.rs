//! The composition root: builds every adapter and module from the configuration and runs
//! the application loop that routes their commands.

mod adapter_supervisor;
mod bootstrap;
mod builtins;
mod cli;
mod commands;
mod crash;
mod deprecations;
mod registry;
mod saved_data;
pub mod state;
mod stats_recorder;
mod time_adapter;

pub use bootstrap::{BootError, failure_aside, run};
pub use builtins::{BuiltinError, load_module, style_resolver};
pub use crash::{CrashEntry, CrashOutcome, crash_entries, install_crash_hook};

#[cfg(test)]
mod test_fakes;
