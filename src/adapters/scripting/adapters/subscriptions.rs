//! What both engines read from, and publish to, a script.
//!
//! They read the signals named by a string in its `metadata()`, the bus a `DBus` subscription
//! names and the style sheet a module falls back to, and publish the `signals.time` table.
use crate::features::render::styling::domain::StyleSheetName;
use crate::shared::dbus::domain::BusType;
use crate::shared::events::signals::SignalKind;
use cranky_time::LocalTime;

/// The signal a subscription string names; `DBus` is subscribed with a table, never a name.
pub(super) fn signal_kind_named(name: &str) -> Option<SignalKind> {
    match name {
        "time" => Some(SignalKind::Time),
        "hyprland" => Some(SignalKind::Hyprland),
        "systray" => Some(SignalKind::Systray),
        "metrics" => Some(SignalKind::Metrics),
        "mpris" => Some(SignalKind::Mpris),
        _ => None,
    }
}

/// The bus a `DBus` subscription names: the system bus for `"system"`, else the session bus.
pub(super) fn bus_type_named(name: Option<&str>) -> BusType {
    if name == Some("system") {
        BusType::System
    } else {
        BusType::Session
    }
}

/// `styles`, or the style sheet named after the module when there are none.
pub(super) fn with_default_style(
    mut styles: Vec<StyleSheetName>,
    module_name: &str,
) -> Vec<StyleSheetName> {
    if styles.is_empty()
        && let Ok(default_sheet) = StyleSheetName::new(module_name)
    {
        styles.push(default_sheet);
    }
    styles
}

/// The `signals.time` table, serialised the same way into Lua and Rhai. `zone_name` is `None`
/// when the zone has no known database name, and reaches Lua as `nil` and Rhai as `()`.
#[derive(Debug, serde::Serialize)]
pub(super) struct TimeTable<'time> {
    rfc3339: String,
    zone_name: Option<&'time str>,
    abbreviation: &'time str,
    offset_seconds: i64,
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
}

impl<'time> TimeTable<'time> {
    /// The table for `time`.
    pub(super) fn new(time: &'time LocalTime) -> Self {
        Self {
            rfc3339: time.to_string(),
            zone_name: time.zone_name(),
            abbreviation: time.abbreviation(),
            offset_seconds: time.offset_seconds(),
            year: time.year(),
            month: time.month(),
            day: time.day(),
            hour: time.hour(),
            minute: time.minute(),
            second: time.second(),
        }
    }
}
