//! The concrete store: file, https and embedded fetchers, the decoders and the loading store, and the theme icon
//! loader.

mod decode;
mod fetch;
mod fetch_file;
mod fetch_https;
mod held;
mod store;
mod svg;
mod theme_icon;

pub use fetch::SystemFetcher;
pub use held::{picture_of_bytes, picture_of_file, picture_of_pixels};
pub use store::LoadingImageStore;
pub use theme_icon::ThemeIconLoader;
