//! The builtin images `ui.image` names `embedded:<name>`, compiled into the binary.

/// Every builtin image as `(file name, bytes)`, each one an `include_bytes!` of a file of
/// `assets/images/`.
const IMAGES: &[(&str, &[u8])] = &[];

/// The bytes of the builtin image `name`, if the binary embeds one.
#[must_use]
pub fn source(name: &str) -> Option<&'static [u8]> {
    IMAGES
        .iter()
        .find(|(embedded, _)| *embedded == name)
        .map(|(_, content)| *content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_every_listed_image_has_bytes_and_an_unknown_one_is_not_there() {
        assert!(IMAGES.iter().all(|(_, content)| !content.is_empty()));
        assert_eq!(source("nope.svg"), None);
    }
}
