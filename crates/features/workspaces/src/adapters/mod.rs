//! The Hyprland side of workspaces: queries its IPC socket, follows its event socket, and
//! keeps the hub's hyprland state current.
pub mod dispatch;
pub mod hyprland;
pub mod inconsistency;
pub mod parser;
mod signal_loop;
#[cfg(test)]
mod tests;
