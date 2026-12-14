//! The brightness service and the adapters that read and write the backlights.
mod combined;
mod ddc;
mod fallback;
mod login1;
mod service;
mod sysfs;
mod watcher;

pub use combined::{CombinedSource, RoutingWriter};
pub use ddc::{DdcBacklights, I2cTransport};
pub use fallback::FallbackWriter;
pub use login1::Login1Writer;
pub use service::BrightnessService;
pub use sysfs::SysfsBacklights;
pub use watcher::LevelWatcher;
