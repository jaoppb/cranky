//! The bound on the names and descriptions a server sends.

/// The most bytes kept of a name or description.
const MAX_BYTES: usize = 256;

/// `bytes` as text, invalid UTF-8 replaced, cut to 256 bytes at a character boundary.
#[must_use]
pub fn bounded(bytes: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    if text.len() > MAX_BYTES {
        let end = (0..=MAX_BYTES)
            .rev()
            .find(|end| text.is_char_boundary(*end))
            .unwrap_or(0);
        text.truncate(end);
    }
    text
}

/// The label of a device: its description, or `name` when it has none.
#[must_use]
pub fn description(description: Option<&[u8]>, name: &str) -> String {
    description.map_or_else(|| name.to_owned(), bounded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_256_bytes_pass_whole_and_257_are_cut() {
        assert_eq!(bounded(&[b'a'; 256]).len(), 256);
        assert_eq!(bounded(&[b'a'; 257]).len(), 256);
    }

    #[test]
    fn test_a_cut_never_splits_a_character() {
        let text = format!("{}é", "a".repeat(255));
        assert_eq!(bounded(text.as_bytes()), "a".repeat(255));
    }

    #[test]
    fn test_invalid_utf8_is_replaced() {
        assert_eq!(bounded(&[b'a', 0xFF]), "a\u{FFFD}");
    }

    #[test]
    fn test_an_absent_description_becomes_the_name() {
        assert_eq!(description(None, "alsa"), "alsa");
        assert_eq!(description(Some(b"Speakers"), "alsa"), "Speakers");
    }
}
