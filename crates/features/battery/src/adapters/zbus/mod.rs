//! The D-Bus `UPower` adapter: reads the batteries of `org.freedesktop.UPower` and reloads them
//! whenever `UPower` says something changed.
mod loader;
pub mod watcher;

pub use watcher::ZbusBatteryAdapter;
#[cfg(test)]
mod tests;
