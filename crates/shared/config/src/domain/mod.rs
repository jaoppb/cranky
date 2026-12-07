//! Configuration types the rest of the bar reads, independent of the TOML they were parsed from.
pub mod config;
pub mod margin;
pub mod metrics;
#[cfg(test)]
mod metrics_tests;
pub mod module;
pub mod root;
pub mod style;
#[cfg(test)]
pub mod tests;
#[cfg(test)]
mod tests_root;
pub mod types;

pub use config::*;
pub use margin::*;
pub use metrics::*;
pub use module::*;
pub use root::*;
pub use style::*;
pub use types::*;
