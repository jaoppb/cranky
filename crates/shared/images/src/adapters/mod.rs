//! The concrete store: file and https fetchers, the decoder and the loading store.

mod decode;
mod fetch;
mod fetch_file;
mod fetch_https;
mod store;

pub use fetch::SystemFetcher;
pub use store::LoadingImageStore;
