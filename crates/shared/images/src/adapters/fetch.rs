use super::fetch_file::read_file;
use super::fetch_https::{build_agent, get};
use crate::domain::errors::ImageError;
use crate::domain::source::Location;
use crate::ports::ImageFetchPort;

/// Reads files from disk and pictures over https.
pub struct SystemFetcher {
    agent: ureq::Agent,
}

impl SystemFetcher {
    /// A fetcher with its https agent built.
    #[must_use]
    pub fn new() -> Self {
        Self {
            agent: build_agent(),
        }
    }
}

impl Default for SystemFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for SystemFetcher {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SystemFetcher")
            .finish_non_exhaustive()
    }
}

impl ImageFetchPort for SystemFetcher {
    fn fetch(&self, location: &Location) -> Result<Vec<u8>, ImageError> {
        match location {
            Location::File(path) => read_file(path),
            Location::Https(url) => get(&self.agent, url),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn building_the_fetcher_does_not_panic_and_it_fetches_files() {
        let fetcher = SystemFetcher::new();
        let missing = Location::File("/nonexistent/cranky/a.png".into());
        assert!(matches!(
            fetcher.fetch(&missing),
            Err(ImageError::Read { .. })
        ));
    }
}
