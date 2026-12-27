//! The builtin script libraries, compiled into the binary.

/// Every builtin library as `(file name, source)`: each in Lua and in Rhai.
const LIBS: &[(&str, &str)] = &[
    (
        "icons.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/icons.lua"
        )),
    ),
    (
        "icons.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/icons.rhai"
        )),
    ),
    (
        "options.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/options.lua"
        )),
    ),
    (
        "options.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/options.rhai"
        )),
    ),
    (
        "parts.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/parts.lua"
        )),
    ),
    (
        "parts.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/parts.rhai"
        )),
    ),
    (
        "sliders.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/sliders.lua"
        )),
    ),
    (
        "sliders.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/sliders.rhai"
        )),
    ),
    (
        "when.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/when.lua"
        )),
    ),
    (
        "when.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/when.rhai"
        )),
    ),
    (
        "entry.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/entry.lua"
        )),
    ),
    (
        "entry.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/lib/entry.rhai"
        )),
    ),
];

/// The source of the builtin library `<name>.<extension>`, if the binary embeds one.
#[must_use]
pub fn source(name: &str, extension: &str) -> Option<&'static str> {
    let file_name = format!("{name}.{extension}");
    LIBS.iter()
        .find(|(embedded, _)| *embedded == file_name)
        .map(|(_, content)| *content)
}

/// The file names of every builtin library, such as `options.lua`, in a fixed order.
pub fn file_names() -> impl Iterator<Item = &'static str> {
    LIBS.iter().map(|(file_name, _)| *file_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_every_listed_library_has_a_source_in_both_engines() {
        for extension in ["lua", "rhai"] {
            let empty: Vec<&str> = ["entry", "icons", "options", "parts", "sliders", "when"]
                .into_iter()
                .filter(|name| source(name, extension).unwrap_or_default().is_empty())
                .collect();
            assert!(empty.is_empty(), "{extension}: {empty:?}");
        }
        assert!(file_names().all(|file_name| {
            let (name, extension) = file_name.split_once('.').unwrap_or_default();
            !source(name, extension).unwrap_or_default().is_empty()
        }));
    }

    #[test]
    fn test_an_unknown_library_or_extension_has_no_source() {
        assert_eq!(source("nope", "lua"), None);
        assert_eq!(source("options", "py"), None);
    }
}
