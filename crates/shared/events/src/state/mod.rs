//! The state each source publishes on the hub.
//!
//! The default audio devices, the batteries, the brightness, the tray items, the metrics snapshot,
//! the media players, the notifications and the Hyprland workspaces and monitors.
pub mod audio;
pub mod battery;
pub mod brightness;
pub mod metrics;
pub mod mpris;
pub mod notification_command;
mod notification_request;
pub mod notifications;
pub mod systray;
pub mod workspaces;
