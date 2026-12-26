//! The builtin images `ui.image` names `embedded:<name>`, compiled into the binary.

/// Every builtin image as `(file name, bytes)`, each one an `include_bytes!` of a file of
/// `assets/images/`.
const IMAGES: &[(&str, &[u8])] = &[
    (
        "cog-pressed.svg",
        include_bytes!("../../../../assets/images/cog-pressed.svg"),
    ),
    (
        "cog.svg",
        include_bytes!("../../../../assets/images/cog.svg"),
    ),
];

/// The bytes of the builtin image `name`, if the binary embeds one.
#[must_use]
pub fn source(name: &str) -> Option<&'static [u8]> {
    IMAGES
        .iter()
        .find(|(embedded, _)| *embedded == name)
        .map(|(_, content)| *content)
}

/// The file names of every builtin image, in a fixed order.
pub fn file_names() -> impl Iterator<Item = &'static str> {
    IMAGES.iter().map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_every_listed_image_has_bytes_and_an_unknown_one_is_not_there() {
        assert!(IMAGES.iter().all(|(_, content)| !content.is_empty()));
        assert!(file_names().all(|name| source(name).is_some()));
        assert_eq!(source("nope.svg"), None);
    }
}
