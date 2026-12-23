//! The builtin module scripts, compiled into the binary.

/// Every builtin module script as `(file name, source)`: each module in Lua and in Rhai.
const MODULES: &[(&str, &str)] = &[
    (
        "bar.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/bar.lua"
        )),
    ),
    (
        "bar.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/bar.rhai"
        )),
    ),
    (
        "clock.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/clock.lua"
        )),
    ),
    (
        "clock.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/clock.rhai"
        )),
    ),
    (
        "calendar.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/calendar.lua"
        )),
    ),
    (
        "calendar.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/calendar.rhai"
        )),
    ),
    (
        "workspace.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/workspace.lua"
        )),
    ),
    (
        "workspace.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/workspace.rhai"
        )),
    ),
    (
        "systray.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/systray.lua"
        )),
    ),
    (
        "systray.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/systray.rhai"
        )),
    ),
    (
        "metrics.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/metrics.lua"
        )),
    ),
    (
        "metrics.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/metrics.rhai"
        )),
    ),
    (
        "battery.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/battery.lua"
        )),
    ),
    (
        "battery.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/battery.rhai"
        )),
    ),
    (
        "brightness.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/brightness.lua"
        )),
    ),
    (
        "brightness.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/brightness.rhai"
        )),
    ),
    (
        "metrics_popup.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/metrics_popup.lua"
        )),
    ),
    (
        "metrics_popup.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/metrics_popup.rhai"
        )),
    ),
    (
        "metrics_card.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/metrics_card.lua"
        )),
    ),
    (
        "metrics_card.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/metrics_card.rhai"
        )),
    ),
    (
        "mpris_popup.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/mpris_popup.lua"
        )),
    ),
    (
        "mpris_popup.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/mpris_popup.rhai"
        )),
    ),
    (
        "mpris_card.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/mpris_card.lua"
        )),
    ),
    (
        "mpris_card.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/mpris_card.rhai"
        )),
    ),
    (
        "mpris.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/mpris.lua"
        )),
    ),
    (
        "mpris.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/mpris.rhai"
        )),
    ),
    (
        "volume.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/volume.lua"
        )),
    ),
    (
        "volume.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/volume.rhai"
        )),
    ),
    (
        "drawer_toggle.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/drawer_toggle.lua"
        )),
    ),
    (
        "drawer_toggle.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/drawer_toggle.rhai"
        )),
    ),
    (
        "quick_actions.lua",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/quick_actions.lua"
        )),
    ),
    (
        "quick_actions.rhai",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/widgets/quick_actions.rhai"
        )),
    ),
];

/// The source of the builtin module script `<name>.<extension>`, if the binary embeds one.
#[must_use]
pub fn source(name: &str, extension: &str) -> Option<&'static str> {
    let file_name = format!("{name}.{extension}");
    MODULES
        .iter()
        .find(|(embedded, _)| *embedded == file_name)
        .map(|(_, content)| *content)
}

/// The file names of every builtin module script, such as `clock.lua`, in a fixed order.
pub fn file_names() -> impl Iterator<Item = &'static str> {
    MODULES.iter().map(|(file_name, _)| *file_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every builtin module.
    const NAMES: [&str; 16] = [
        "bar",
        "clock",
        "calendar",
        "workspace",
        "systray",
        "metrics",
        "metrics_popup",
        "metrics_card",
        "mpris",
        "mpris_card",
        "mpris_popup",
        "battery",
        "brightness",
        "volume",
        "drawer_toggle",
        "quick_actions",
    ];

    #[test]
    fn test_every_module_is_embedded_in_both_engines() {
        let missing: Vec<String> = NAMES
            .iter()
            .flat_map(|name| ["lua", "rhai"].map(|extension| format!("{name}.{extension}")))
            .filter(|file_name| !file_names().any(|embedded| embedded == file_name))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
        assert!(file_names().all(|file_name| {
            let (name, extension) = file_name.split_once('.').unwrap_or_default();
            !source(name, extension).unwrap_or_default().is_empty()
        }));
    }

    #[test]
    fn test_an_unknown_module_or_extension_has_no_source() {
        assert_eq!(source("nope", "lua"), None);
        assert_eq!(source("clock", "py"), None);
    }

    #[test]
    fn test_file_names_list_one_entry_per_embedded_script() {
        let names: Vec<&str> = file_names().collect();
        assert_eq!(names.len(), MODULES.len());
        assert!(names.contains(&"clock.lua"));
        assert!(names.contains(&"clock.rhai"));
    }
}
