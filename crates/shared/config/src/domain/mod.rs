//! Configuration types the rest of the bar reads, independent of the TOML they were parsed from.
pub mod animation;
pub mod bar;
pub mod bar_error;
pub mod bar_resolve;
pub mod bar_rule;
pub mod bar_types;
mod bar_validation;
pub mod bar_variant;
pub mod bars;
pub mod config;
pub mod easing;
pub mod images;
pub mod margin;
pub mod metrics;
#[cfg(test)]
mod metrics_tests;
pub mod module;
pub mod mpris;
pub mod notifications;
pub mod placement;
pub mod resolution;
pub mod stats;
pub mod style;
#[cfg(test)]
pub mod tests;
#[cfg(test)]
mod tests_resolve;
pub mod types;
pub mod wording;

pub use animation::*;
pub use bar::*;
pub use bar_error::*;
pub use bar_resolve::*;
pub use bar_rule::*;
pub use bar_types::*;
pub use bar_variant::VariantOutputs;
pub use bars::*;
pub use config::*;
pub use easing::*;
pub use images::*;
pub use margin::*;
pub use metrics::*;
pub use module::*;
pub use mpris::*;
pub use notifications::*;
pub use placement::*;
pub use resolution::*;
pub use stats::*;
pub use style::*;
pub use types::*;
pub use wording::*;
