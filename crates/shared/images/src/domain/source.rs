//! What a script names as a picture, and where that is read from.

use super::errors::ImageError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What a script gave `ui.image` as `src`, untouched.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ImageSrc(String);

/// Where a source is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// A file on this machine.
    File(PathBuf),
    /// An `https://` URL, whole.
    Https(String),
    /// An image cranky carries, or the user's file of the same name: a bare file name.
    Embedded(String),
}

impl ImageSrc {
    /// Wraps the string as the script wrote it.
    #[must_use]
    pub fn new(src: impl Into<String>) -> Self {
        Self(src.into())
    }

    /// The string as the script wrote it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Where the source is read from.
    ///
    /// # Errors
    /// [`ImageError::Unsupported`] for anything but a `file://` URL, an absolute path, an
    /// `https://` URL or `embedded:` followed by a file name.
    pub fn location(&self) -> Result<Location, ImageError> {
        let src = self.0.as_str();
        if src.starts_with('/') {
            return Ok(Location::File(PathBuf::from(src)));
        }
        if let Some(rest) = src.strip_prefix("file://") {
            return file_url_path(rest).ok_or_else(|| self.unsupported());
        }
        if src.starts_with("https://") {
            return Ok(Location::Https(src.to_owned()));
        }
        if let Some(name) = src
            .strip_prefix("embedded:")
            .filter(|name| is_file_name(name))
        {
            return Ok(Location::Embedded(name.to_owned()));
        }
        Err(self.unsupported())
    }

    fn unsupported(&self) -> ImageError {
        ImageError::Unsupported(self.0.clone())
    }
}

/// Whether `name` is one plain file name, which cannot leave the directory it is joined to.
fn is_file_name(name: &str) -> bool {
    Path::new(name)
        .file_name()
        .is_some_and(|file_name| file_name == name)
}

/// The file a `file://` URL names, given what follows the scheme: an absolute path, possibly
/// after the `localhost` host.
fn file_url_path(rest: &str) -> Option<Location> {
    let path = if rest.starts_with('/') {
        rest
    } else {
        let (host, _) = rest.split_once('/')?;
        if host != "localhost" {
            return None;
        }
        rest.strip_prefix("localhost")?
    };
    Some(Location::File(PathBuf::from(percent_decode(path))))
}

/// `text` with its `%XX` escapes replaced by the bytes they stand for; an invalid escape is kept
/// as written.
fn percent_decode(text: &str) -> String {
    let mut bytes = text.bytes();
    let mut decoded = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            decoded.push(byte);
            continue;
        }
        let mut lookahead = bytes.clone();
        match (
            lookahead.next().and_then(hex),
            lookahead.next().and_then(hex),
        ) {
            (Some(high), Some(low)) => {
                decoded.push(high.saturating_mul(16).saturating_add(low));
                bytes = lookahead;
            }
            _ => decoded.push(byte),
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// The value of one hexadecimal digit.
const fn hex(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit.saturating_sub(b'0')),
        b'a'..=b'f' => Some(digit.saturating_sub(b'a').saturating_add(10)),
        b'A'..=b'F' => Some(digit.saturating_sub(b'A').saturating_add(10)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn location(src: &str) -> Result<Location, ImageError> {
        ImageSrc::new(src).location()
    }

    fn file(path: &str) -> Location {
        Location::File(PathBuf::from(path))
    }

    #[test]
    fn an_absolute_path_is_a_file_as_is() {
        assert_eq!(location("/a/b.png").unwrap(), file("/a/b.png"));
    }

    #[test]
    fn a_file_url_is_decoded() {
        assert_eq!(location("file:///a/b%20c.png").unwrap(), file("/a/b c.png"));
        assert_eq!(
            location("file:///a/%E2%82%AC.png").unwrap(),
            file("/a/€.png")
        );
    }

    #[test]
    fn an_invalid_escape_is_kept_literally() {
        assert_eq!(location("file:///a/%zz%4").unwrap(), file("/a/%zz%4"));
    }

    #[test]
    fn localhost_is_dropped() {
        assert_eq!(location("file://localhost/a.png").unwrap(), file("/a.png"));
    }

    #[test]
    fn an_https_url_is_kept_whole() {
        assert_eq!(
            location("https://x/y.jpg").unwrap(),
            Location::Https("https://x/y.jpg".to_owned())
        );
    }

    #[test]
    fn an_embedded_source_names_one_file() {
        assert_eq!(
            location("embedded:cog.svg").unwrap(),
            Location::Embedded("cog.svg".to_owned())
        );
    }

    #[test]
    fn everything_else_is_unsupported() {
        for src in [
            "http://x",
            "cover.png",
            "data:image/png;base64,AA",
            "file://host/a.png",
            "file://localhost",
            "embedded:",
            "embedded:..",
            "embedded:../cog.svg",
            "embedded:a/cog.svg",
            "embedded:/etc/passwd",
            "embedded:cog.svg/",
            "",
        ] {
            assert!(
                matches!(location(src), Err(ImageError::Unsupported(ref text)) if text == src),
                "{src:?}"
            );
        }
    }
}
