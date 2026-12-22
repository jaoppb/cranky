//! The state each source publishes on the hub: the default audio devices, the batteries, the brightness, the tray items, the metrics snapshot,
//! the media players and the Hyprland workspaces and monitors.
pub mod audio;
pub mod battery;
pub mod brightness;
pub mod metrics;
pub mod mpris;
pub mod systray;
pub mod workspaces;
