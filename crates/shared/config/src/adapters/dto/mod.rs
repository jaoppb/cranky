//! Serde DTOs mirroring `config.toml`, each converting into its domain config type.
mod bar;
mod bars;
mod margin;
mod module;
pub mod root;
mod rule;
mod style;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_animation;
#[cfg(test)]
mod tests_bars;
#[cfg(test)]
mod tests_config;
#[cfg(test)]
mod tests_defaults;
#[cfg(test)]
mod tests_rules;

#[cfg(test)]
use margin::*;
pub use root::ConfigDto;
#[cfg(test)]
use style::*;
