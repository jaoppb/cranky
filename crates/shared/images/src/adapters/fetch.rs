use super::fetch_file::read_file;
use super::fetch_https::{build_agent, get};
use crate::domain::errors::ImageError;
use crate::domain::source::Location;
use crate::ports::ImageFetchPort;
use std::io::ErrorKind;
use std::path::PathBuf;

/// The bytes the binary carries for an `embedded:` name.
type Builtin = fn(&str) -> Option<&'static [u8]>;

/// Reads files from disk, pictures over https and `embedded:` images.
pub struct SystemFetcher {
    agent: ureq::Agent,
    directories: Vec<PathBuf>,
    builtin: Builtin,
}

impl SystemFetcher {
    /// A fetcher that looks for an `embedded:` image in `directories`, the first that has the
    /// file winning, and then in the binary.
    #[must_use]
    pub fn new(directories: Vec<PathBuf>) -> Self {
        Self {
            agent: build_agent(),
            directories,
            builtin: cranky_embedded::images::source,
        }
    }

    fn embedded(&self, name: &str, max_bytes: u64) -> Result<Vec<u8>, ImageError> {
        for directory in &self.directories {
            match read_file(&directory.join(name), max_bytes) {
                Err(ImageError::Read { source, .. }) if source.kind() == ErrorKind::NotFound => (),
                found => return found,
            }
        }
        (self.builtin)(name)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| ImageError::NoSuchImage(name.to_owned()))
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
    fn fetch(&self, location: &Location, max_bytes: u64) -> Result<Vec<u8>, ImageError> {
        match location {
            Location::File(path) => read_file(path, max_bytes),
            Location::Https(url) => get(&self.agent, url, max_bytes),
            Location::Embedded(name) => self.embedded(name, max_bytes),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn building_the_fetcher_does_not_panic_and_it_fetches_files() {
        let fetcher = SystemFetcher::new(Vec::new());
        let missing = Location::File("/nonexistent/cranky/a.png".into());
        assert!(matches!(
            fetcher.fetch(&missing, 1024),
            Err(ImageError::Read { .. })
        ));
    }

    fn builtin_cog(name: &str) -> Option<&'static [u8]> {
        (name == "cog.svg").then_some(b"builtin")
    }

    /// The user's file wins over the binary's copy, directory by directory, and a name nobody
    /// has is an error of its own.
    #[test]
    fn an_embedded_image_comes_from_the_first_place_that_has_it() {
        let home = cranky_test_utils::TestHome::new("images-embedded");
        let first = home.path().join("first");
        let second = home.path().join("second");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let mut fetcher = SystemFetcher::new(vec![first.clone(), second.clone()]);
        fetcher.builtin = builtin_cog;
        let cog =
            |fetcher: &SystemFetcher| fetcher.fetch(&Location::Embedded("cog.svg".into()), 1024);

        assert_eq!(cog(&fetcher).unwrap(), b"builtin");
        std::fs::write(second.join("cog.svg"), "second").unwrap();
        assert_eq!(cog(&fetcher).unwrap(), b"second");
        std::fs::write(first.join("cog.svg"), "first").unwrap();
        assert_eq!(cog(&fetcher).unwrap(), b"first");
        assert!(matches!(
            fetcher.fetch(&Location::Embedded("nope.svg".into()), 1024),
            Err(ImageError::NoSuchImage(name)) if name == "nope.svg"
        ));
    }

    /// A user file that exists but cannot be read is reported, not silently replaced.
    #[test]
    fn an_unreadable_user_image_does_not_fall_back() {
        let home = cranky_test_utils::TestHome::new("images-unreadable");
        std::fs::create_dir_all(home.path().join("cog.svg")).unwrap();
        let mut fetcher = SystemFetcher::new(vec![home.path().to_path_buf()]);
        fetcher.builtin = builtin_cog;

        assert!(matches!(
            fetcher.fetch(&Location::Embedded("cog.svg".into()), 1024),
            Err(ImageError::Read { .. })
        ));
    }
}
