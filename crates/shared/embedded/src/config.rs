//! The default configuration file, compiled into the binary.

/// The text of the default `config.toml`, the repository's example configuration.
#[must_use]
pub const fn source() -> &'static str {
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_default_config_is_the_example_with_a_root_section() {
        assert!(source().contains("[root]"));
        assert!(source().contains("[rendering]"));
    }
}
