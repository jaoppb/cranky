//! The signal hub, the signal kinds modules subscribe to, and the state they carry.

pub mod bar_state;
mod demand;
pub mod hub;
pub mod hyprland;
mod kind;
pub mod monitor_info;
mod notification_channels;
mod requests;
mod systray_menu;
#[cfg(test)]
pub mod tests;

pub use bar_state::*;
pub use demand::{PositionWatch, ProcessWatch};
pub use hub::*;
pub use hyprland::*;
pub use kind::*;
pub use requests::{AudioRequestLender, AudioRequestLoan, RequestLender, RequestLoan};
