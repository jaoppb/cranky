//! The concrete store: file, https and embedded fetchers, the decoders and the loading store, and the theme icon
//! loader.

mod decode;
mod fetch;
mod fetch_file;
mod fetch_https;
mod store;
mod svg;
mod theme_icon;

pub use fetch::SystemFetcher;
pub use store::LoadingImageStore;
pub use theme_icon::ThemeIconLoader;
