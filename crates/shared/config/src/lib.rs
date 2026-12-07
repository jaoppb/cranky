//! The user configuration: its typed domain model and the adapter that loads
//! `config.toml` in the cranky config directory (`$XDG_CONFIG_HOME/cranky`, else `~/.config/cranky`).
pub mod adapters;
pub mod domain;
pub mod ports;
