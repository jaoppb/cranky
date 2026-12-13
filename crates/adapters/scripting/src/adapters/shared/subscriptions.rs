//! What both engines read from, and publish to, a script.
//!
//! They read the signals named by a string in its `metadata()`, the bus a `DBus` subscription
//! names and the style sheet a module falls back to, and publish the `signals.time` table.
use cranky_config::domain::Visibility;
use cranky_dbus::domain::BusType;
use cranky_events::signals::{BarStatesMap, SignalKind};
use cranky_render::styling::domain::StyleSheetName;
use cranky_time::LocalTime;
use std::collections::BTreeMap;

/// The signal a subscription string names; `DBus` is subscribed with a table, never a name.
pub(in crate::adapters) fn signal_kind_named(name: &str) -> Option<SignalKind> {
    match name {
        "time" => Some(SignalKind::Time),
        "hyprland" => Some(SignalKind::Hyprland),
        "systray" => Some(SignalKind::Systray),
        "metrics" => Some(SignalKind::Metrics),
        "mpris" => Some(SignalKind::Mpris),
        "bars" => Some(SignalKind::Bars),
        _ => None,
    }
}

/// The bus a `DBus` subscription names: the system bus for `"system"`, else the session bus.
pub(in crate::adapters) fn bus_type_named(name: Option<&str>) -> BusType {
    if name == Some("system") {
        BusType::System
    } else {
        BusType::Session
    }
}

/// `styles`, or the style sheet named after the module when there are none.
pub(in crate::adapters) fn with_default_style(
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

/// The `signals.bars` table: `bars[name][output].visible`, the same in Lua and Rhai.
///
/// `visible` follows the state the app published, which changes when a transition starts.
#[derive(Debug, serde::Serialize)]
pub(in crate::adapters) struct BarsTable(BTreeMap<String, BTreeMap<String, BarEntry>>);

/// One bar on one output, as a script sees it: a table holding `visible`.
#[derive(Debug)]
struct BarEntry {
    visibility: Visibility,
}

impl serde::Serialize for BarEntry {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut entry = serializer.serialize_struct("BarEntry", 1)?;
        entry.serialize_field("visible", &(self.visibility == Visibility::Shown))?;
        entry.end()
    }
}

impl BarsTable {
    /// The table for `states`.
    pub(in crate::adapters) fn new(states: &BarStatesMap) -> Self {
        let mut bars: BTreeMap<String, BTreeMap<String, BarEntry>> = BTreeMap::new();
        for (site, state) in states {
            let entry = BarEntry {
                visibility: state.visibility(),
            };
            bars.entry(site.bar().as_str().to_string())
                .or_default()
                .insert(site.output().as_str().to_string(), entry);
        }
        Self(bars)
    }
}

/// The `signals.time` table, serialised the same way into Lua and Rhai. `zone_name` is `None`
/// when the zone has no known database name, and reaches Lua as `nil` and Rhai as `()`.
#[derive(Debug, serde::Serialize)]
pub(in crate::adapters) struct TimeTable<'time> {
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
    pub(in crate::adapters) fn new(time: &'time LocalTime) -> Self {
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
