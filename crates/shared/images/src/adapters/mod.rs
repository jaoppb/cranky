//! The concrete store: file, https and embedded fetchers, the decoders and the loading store.

mod decode;
mod fetch;
mod fetch_file;
mod fetch_https;
mod store;
mod svg;

pub use fetch::SystemFetcher;
pub use store::LoadingImageStore;
pub use svg::rasterize_square;
