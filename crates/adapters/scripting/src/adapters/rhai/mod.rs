//! The Rhai engine: compiles a module script and runs its `init`, `metadata`, `refresh` and
//! `render` functions.
pub mod api;
mod bar;
mod bound_value;
mod dsl_audio;
mod dsl_bar;
mod dsl_brightness;
mod dsl_elements;
mod dsl_format;
mod dsl_hyprland;
mod dsl_leaf;
mod dsl_metrics;
mod dsl_mpris;
mod dsl_notifications;
mod dsl_popup;
mod dsl_store;
mod dsl_sys;
mod dsl_systray;
mod dsl_time;
mod helpers;
mod library;
mod metadata;
mod module;
mod module_port;
mod slider_map;
mod sync;
#[cfg(test)]
pub(in crate::adapters) mod tests;

pub use module::RhaiModule;
