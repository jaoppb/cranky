//! The signal hub, the signal kinds modules subscribe to, and the state they carry.

pub mod bar_state;
pub mod hub;
pub mod hyprland;
pub mod monitor_info;
#[cfg(test)]
pub mod tests;

pub use bar_state::*;
pub use hub::*;
pub use hyprland::*;
