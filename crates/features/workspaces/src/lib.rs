//! Hyprland workspaces and monitors: reads the compositor's state over its IPC sockets and
//! publishes every change to modules through the hub's hyprland signal.
pub mod adapters;
/// The port the adapter reads the window manager through, and the errors that can fail it.
pub mod ports;
