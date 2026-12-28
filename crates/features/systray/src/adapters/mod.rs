//! The D-Bus side of the tray: claims or joins the `StatusNotifierWatcher`, follows each item's
//! properties and signals, and routes click and scroll actions back to the item.
mod action_invoker;
mod cleaner;
mod fetcher;
mod host;
pub mod icon_resolver;
mod menu_controller;
mod menu_icons;
mod menu_layout;
mod menu_proxy;
mod menu_session;
mod menu_state;
mod owner_changes;
mod signal_loop;
mod sni_adapter;
mod sni_event;
mod sni_menu;
mod sni_proxy;
mod tray_items;
mod watcher;

#[cfg(test)]
mod tests;

pub use sni_adapter::SniAdapter;
