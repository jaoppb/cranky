//! The D-Bus side of the tray: claims or joins the `StatusNotifierWatcher`, follows each item's
//! properties and signals, and routes click and scroll actions back to the item.
mod action_invoker;
mod cleaner;
mod fetcher;
mod host;
mod icon_file;
pub mod icon_resolver;
mod owner_changes;
mod signal_loop;
mod sni_adapter;
mod sni_event;
mod sni_proxy;
mod tray_items;
mod watcher;

#[cfg(test)]
mod tests;

pub use sni_adapter::SniAdapter;
