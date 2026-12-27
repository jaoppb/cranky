//! The builtin style sheets, compiled into the binary.

/// Every builtin style sheet as `(name, source)`.
const STYLES: &[(&str, &str)] = &[
    (
        "base",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/base.css"
        )),
    ),
    (
        "bar",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/bar.css"
        )),
    ),
    (
        "clock",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/clock.css"
        )),
    ),
    (
        "calendar",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/calendar.css"
        )),
    ),
    (
        "workspace",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/workspace.css"
        )),
    ),
    (
        "drawer_toggle",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/drawer_toggle.css"
        )),
    ),
    (
        "quick_actions",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/quick_actions.css"
        )),
    ),
    (
        "metrics",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/metrics.css"
        )),
    ),
    (
        "card",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/card.css"
        )),
    ),
    (
        "parts",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/parts.css"
        )),
    ),
    (
        "slider",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/slider.css"
        )),
    ),
    (
        "metrics_popup",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/metrics_popup.css"
        )),
    ),
    (
        "metrics_card",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/metrics_card.css"
        )),
    ),
    (
        "mpris_card",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/mpris_card.css"
        )),
    ),
    (
        "mpris_popup",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/mpris_popup.css"
        )),
    ),
    (
        "systray",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/systray.css"
        )),
    ),
    (
        "battery",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/battery.css"
        )),
    ),
    (
        "brightness",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/brightness.css"
        )),
    ),
    (
        "mpris",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/mpris.css"
        )),
    ),
    (
        "volume",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/volume.css"
        )),
    ),
    (
        "notification_toasts",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/notification_toasts.css"
        )),
    ),
    (
        "notifications",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/notifications.css"
        )),
    ),
    (
        "notifications_list",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../assets/styles/notifications_list.css"
        )),
    ),
];

/// The source of the builtin style sheet `name`, if the binary embeds one.
#[must_use]
pub fn source(name: &str) -> Option<&'static str> {
    STYLES
        .iter()
        .find(|(embedded, _)| *embedded == name)
        .map(|(_, content)| *content)
}

/// The names of every builtin style sheet, such as `base`, in a fixed order.
pub fn names() -> impl Iterator<Item = &'static str> {
    STYLES.iter().map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_every_listed_style_has_a_source() {
        for name in names() {
            assert!(!source(name).unwrap_or_default().is_empty(), "{name}");
        }
    }

    #[test]
    fn test_the_base_sheet_is_embedded_and_an_unknown_one_is_not() {
        assert!(source("base").unwrap_or_default().contains("bar {"));
        assert_eq!(source("nope"), None);
    }
}
